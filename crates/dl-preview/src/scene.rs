//! A model as it is drawn by default, and as a textured file.

use std::collections::{BTreeMap, BTreeSet};

use s2_model::{Draw, Model, Part};
use serde_json::json;

use crate::glb::{Glb, List, Use};
use crate::rig::{self, Matrix, Rig};
use crate::surface::{surfaces, Paint};
use crate::{file_name, FileResolver, ModelStats, PreviewError};

/// Parts whose meshes hang on the bones the same way.
pub(crate) struct Group {
    pub parts: Vec<Part>,
    /// A bone of the model each.
    pub inverse_bind: Vec<Matrix>,
}

pub(crate) struct Scene {
    pub rig: Rig,
    pub groups: Vec<Group>,
    /// Everything drawn uses these, shells too.
    pub materials: Vec<String>,
}

fn bad(e: s2_model::Error) -> PreviewError {
    PreviewError::Decode(e.to_string())
}

/// Hulls the game draws inside out; a viewer would show them as a black skin.
fn is_shell(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains("outline") || name.contains("jitter")
}

/// The inverse bind pose a mesh stores for each bone of the model it names. The engine skins with these,
/// not with the skeleton's own rest.
fn stored_inverse(model: &Model, mesh: usize) -> Result<BTreeMap<usize, Matrix>, PreviewError> {
    let Some(m) = model.mesh(mesh) else { return Ok(BTreeMap::new()) };
    let (table, starts) = model.remapping().map_err(bad)?;
    let run = starts.get(mesh).and_then(|&s| table.get(usize::try_from(s).ok()?..)).unwrap_or_default();
    let bones = m.skeleton().map_err(bad)?.bones;
    Ok(bones.iter().zip(run).filter_map(|(b, &to)| Some((usize::try_from(to).ok()?, rig::columns(&b.inv_bind_pose)))).collect())
}

fn alike(a: &Matrix, b: &Matrix) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1e-4 * a.abs().max(1.0))
}

impl Scene {
    pub fn read(model: &Model) -> Result<Scene, PreviewError> {
        let rig = Rig::read(model)?;
        let draws = model.default_draws().map_err(bad)?;
        let materials: BTreeSet<&str> = draws.iter().map(|d| d.material.as_str()).collect();
        let materials = materials.into_iter().map(String::from).collect();
        let shell = |d: &Draw| is_shell(file_name(&d.material)) || model.mesh(d.mesh).is_some_and(|m| is_shell(&m.entry().name));
        let body: Vec<Draw> = draws.iter().filter(|d| !shell(d)).cloned().collect();
        let draws = if body.is_empty() { draws } else { body };

        // Bones a mesh does not name rest where the skeleton has them.
        let mut sets: Vec<(Vec<Draw>, BTreeMap<usize, Matrix>)> = Vec::new();
        let mut of_mesh: BTreeMap<usize, usize> = BTreeMap::new();
        for d in draws {
            let at = match of_mesh.get(&d.mesh) {
                Some(&at) => at,
                None => {
                    let own = stored_inverse(model, d.mesh)?;
                    let fits = |s: &BTreeMap<usize, Matrix>| own.iter().all(|(bone, m)| s.get(bone).is_none_or(|x| alike(x, m)));
                    let at = sets.iter().position(|(_, s)| fits(s)).unwrap_or_else(|| {
                        sets.push(Default::default());
                        sets.len() - 1
                    });
                    for (bone, m) in own {
                        sets[at].1.entry(bone).or_insert(m);
                    }
                    of_mesh.insert(d.mesh, at);
                    at
                }
            };
            sets[at].0.push(d);
        }
        let groups = sets
            .into_iter()
            .map(|(draws, stored)| {
                let mut inverse_bind = rig.inverse_rest.clone();
                for (bone, m) in stored {
                    if let Some(x) = inverse_bind.get_mut(bone) {
                        *x = m;
                    }
                }
                Ok(Group { parts: model.parts(&draws).map_err(bad)?, inverse_bind })
            })
            .collect::<Result<_, PreviewError>>()?;
        Ok(Scene { rig, groups, materials })
    }

    fn parts(&self) -> impl Iterator<Item = &Part> {
        self.groups.iter().flat_map(|g| &g.parts)
    }

    pub fn stats(&self, clips: usize) -> ModelStats {
        ModelStats {
            vertices: self.parts().map(|p| p.positions.len()).sum(),
            triangles: self.parts().map(|p| p.triangles.len()).sum(),
            bones: self.rig.bones.len(),
            materials: self.materials.len(),
            clips,
        }
    }

    /// The textured model in its bind pose, pictures at most `edge` pixels on the long side (0 = full size).
    pub fn glb(&self, files: &dyn FileResolver, edge: u32) -> Result<Vec<u8>, PreviewError> {
        let mut g = Glb::new();
        let nodes = rig::add_bones(&mut g, &self.rig)?;
        let mut roots: Vec<usize> = nodes.iter().map(|n| n.top).collect();
        let used: BTreeSet<&str> = self.parts().map(|p| p.material.as_str()).collect();
        let used: Vec<&str> = used.into_iter().collect();
        let mut looks = Vec::new();
        for s in surfaces(&mut g, &used, files, edge) {
            looks.push((g.push(List::Materials, s.gltf), s.paint, s.painted_line, s.second_uv));
        }
        for group in &self.groups {
            let mut skin = None;
            for p in group.parts.iter().filter(|p| !p.triangles.is_empty()) {
                let (material, paint, painted_line, second_uv) = looks[used.binary_search(&p.material.as_str()).unwrap_or_default()];
                let mut attributes = json!({ "POSITION": g.floats(&p.positions, Use::Vertex, true)? });
                if !p.normals.is_empty() {
                    attributes["NORMAL"] = g.floats(&p.normals, Use::Vertex, false)?.into();
                }
                if !p.tangents.is_empty() {
                    // The game's bitangent runs down the picture, a glTF one up.
                    let tangents: Vec<[f32; 4]> = p.tangents.iter().map(|&[x, y, z, w]| [x, y, z, -w]).collect();
                    attributes["TANGENT"] = g.floats(&tangents, Use::Vertex, false)?.into();
                }
                if !p.uv0.is_empty() {
                    attributes["TEXCOORD_0"] = g.floats(&p.uv0, Use::Vertex, false)?.into();
                }
                // The page's shader reads the second set whether a part has one or not.
                let second = if p.uv1.is_empty() { &p.uv0 } else { &p.uv1 };
                if second_uv && !second.is_empty() {
                    attributes["TEXCOORD_1"] = g.floats(second, Use::Vertex, false)?.into();
                }
                if paint != Paint::None && !p.colors.is_empty() {
                    let colors: Vec<[f32; 4]> = p.colors.iter().map(|c| painted(*c, paint)).collect();
                    attributes["COLOR_0"] = g.floats(&colors, Use::Vertex, false)?.into();
                }
                if painted_line {
                    let plain = Paint::Tint { strength: 1.0, opacity: true };
                    let mut colors: Vec<[f32; 4]> = p.colors.iter().map(|c| painted(*c, plain)).collect();
                    // The page's shader reads it whether a part is painted or not.
                    colors.resize(p.positions.len(), [1.0; 4]);
                    attributes["COLOR_1"] = g.floats(&colors, Use::Vertex, false)?.into();
                }
                let skinned = nodes.as_ref().filter(|_| p.influences > 0);
                if skinned.is_some() {
                    let (joints, weights) = four(p);
                    attributes["JOINTS_0"] = g.joints(&joints)?.into();
                    attributes["WEIGHTS_0"] = g.floats(&weights, Use::Vertex, false)?.into();
                }
                let name = file_name(&p.material);
                let triangles = g.triangles(&p.triangles)?;
                let mesh = json!({ "name": name, "primitives": [{ "attributes": attributes, "indices": triangles, "material": material }] });
                let mut node = json!({ "name": name, "mesh": g.push(List::Meshes, mesh), "matrix": rig::to_gltf() });
                if let Some(n) = skinned {
                    let s = match skin {
                        Some(s) => s,
                        None => *skin.insert(rig::add_skin(&mut g, n, &group.inverse_bind)?),
                    };
                    node["skin"] = s.into();
                }
                roots.push(g.push(List::Nodes, node));
            }
        }
        g.finish(roots)
    }
}

/// The game stores the tint in sRGB; a `.glb` holds it linear.
fn painted([r, g, b, a]: [f32; 4], paint: Paint) -> [f32; 4] {
    let linear = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    let toward = |c: f32, by: f32| 1.0 + (c - 1.0) * by;
    let tint = |by: f32| [r, g, b].map(|c| toward(linear(c), by).max(0.0));
    let ([r, g, b], a) = match paint {
        Paint::None => ([1.0; 3], 1.0),
        Paint::Tint { strength, opacity } => (tint(strength), if opacity { a } else { 1.0 }),
        Paint::Layer { strength } => (tint(strength * a), 1.0),
    };
    [r, g, b, a]
}

/// The four strongest bones of each vertex, which is what the viewer takes; they sum to 1.
fn four(p: &Part) -> (Vec<[u16; 4]>, Vec<[f32; 4]>) {
    let n = p.influences;
    p.joints.chunks_exact(n).zip(p.weights.chunks_exact(n)).map(|(j, w)| strongest(j, w)).unzip()
}

fn strongest(joints: &[u16], weights: &[f32]) -> ([u16; 4], [f32; 4]) {
    let mut own: Vec<(u16, f32)> = Vec::with_capacity(joints.len());
    for (&j, &w) in joints.iter().zip(weights).filter(|(_, w)| **w > 0.0) {
        match own.iter_mut().find(|x| x.0 == j) {
            Some(x) => x.1 += w,
            None => own.push((j, w)),
        }
    }
    own.sort_by(|a, b| b.1.total_cmp(&a.1));
    own.truncate(4);
    if own.is_empty() {
        own.push((joints.first().copied().unwrap_or(0), 1.0));
    }
    let sum: f32 = own.iter().map(|x| x.1).sum();
    let at = |i: usize| own.get(i).copied().unwrap_or((0, 0.0));
    (std::array::from_fn(|i| at(i).0), std::array::from_fn(|i| at(i).1 / sum))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{material, model, moved, triangle, Triangle, CORNERS};
    use crate::tests::Nothing;

    const BONES: [(&str, i64, [f32; 3]); 2] = [("root", -1, [0.0; 3]), ("head", 0, [0.0, 0.0, 60.0])];

    fn scene(file: &[u8]) -> Scene {
        Scene::read(&Model::parse(file).unwrap()).unwrap()
    }

    struct One(Vec<u8>);
    impl FileResolver for One {
        fn resolve(&self, p: &str) -> Option<Vec<u8>> {
            p.ends_with(".vmat_c").then(|| self.0.clone())
        }
    }

    /// Where each vertex of the first mesh stands when the bones of the file are at rest, in the game's axes.
    fn standing(glb: &[u8]) -> Vec<Vec<[f32; 3]>> {
        let g = gltf::Gltf::from_slice(glb).unwrap();
        let blob = g.blob.as_deref().unwrap();
        let mut world = std::collections::HashMap::new();
        fn walk(n: &gltf::Node, up: [f32; 3], world: &mut std::collections::HashMap<usize, [f32; 3]>) {
            let t = n.transform().decomposed().0;
            let here = std::array::from_fn(|k| up[k] + t[k]);
            world.insert(n.index(), here);
            n.children().for_each(|c| walk(&c, here, world));
        }
        g.document.nodes().filter(|n| n.name() == Some("root")).for_each(|n| walk(&n, [0.0; 3], &mut world));
        let mut out = Vec::new();
        for n in g.document.nodes().filter(|n| n.mesh().is_some()) {
            let skin = n.skin().unwrap();
            let inverse: Vec<[[f32; 4]; 4]> = skin.reader(|_| Some(blob)).read_inverse_bind_matrices().unwrap().collect();
            let joints: Vec<usize> = skin.joints().map(|j| j.index()).collect();
            let p = n.mesh().unwrap().primitives().next().unwrap();
            let r = p.reader(|_| Some(blob));
            let on = r.read_joints(0).unwrap().into_u16();
            out.push(
                r.read_positions()
                    .unwrap()
                    .zip(on)
                    .map(|(v, j)| {
                        let (m, at) = (inverse[usize::from(j[0])], world[&joints[usize::from(j[0])]]);
                        std::array::from_fn(|k| m[0][k] * v[0] + m[1][k] * v[1] + m[2][k] * v[2] + m[3][k] + at[k])
                    })
                    .collect(),
            );
        }
        out
    }

    #[test]
    fn a_mesh_hangs_on_the_bones_as_it_says_itself() {
        // The skeleton rests the head at 60; this mesh was bound with it at 50.
        let own = Triangle { inverse: moved([0.0, 0.0, -50.0]), ..triangle("body", "m/a.vmat", 1) };
        let s = scene(&model(&BONES, &[own], &[]));
        assert_eq!((s.rig.inverse_rest[1][14], s.groups[0].inverse_bind[1][14]), (-60.0, -50.0));
        let shown = standing(&s.glb(&Nothing, 64).unwrap());
        assert_eq!(shown, [CORNERS.map(|[x, y, z]| [x, y, z + 10.0])]);
    }

    #[test]
    fn meshes_that_disagree_get_a_skin_each() {
        let own = |z: f32, mesh, material| Triangle { inverse: moved([0.0, 0.0, z]), ..triangle(mesh, material, 1) };
        let s = scene(&model(&BONES, &[own(-60.0, "a", "m/a.vmat"), own(-50.0, "b", "m/a.vmat"), own(-60.0, "c", "m/c.vmat")], &[]));
        assert_eq!(s.groups.iter().map(|g| g.parts.len()).collect::<Vec<_>>(), [2, 1]);
        let glb = s.glb(&Nothing, 64).unwrap();
        assert_eq!(gltf::Gltf::from_slice(&glb).unwrap().document.skins().count(), 2);
        assert_eq!(standing(&glb).iter().map(|m| m[0][2]).collect::<Vec<_>>(), [60.0, 60.0, 70.0]);
    }

    #[test]
    fn shells_are_left_out_unless_nothing_else_is_there() {
        let all = |s: &Scene| s.parts().map(|p| p.material.clone()).collect::<Vec<_>>();
        let s = scene(&model(&BONES, &[triangle("body", "m/a.vmat", 0), triangle("body_Outline", "m/a2.vmat", 0), triangle("x", "m/jitter_b.vmat", 0)], &[]));
        assert_eq!(all(&s), ["m/a.vmat"]);
        assert_eq!((s.stats(0).triangles, s.materials.len()), (1, 3));
        let s = scene(&model(&BONES, &[triangle("body_outline", "m/a.vmat", 0)], &[]));
        assert_eq!(all(&s), ["m/a.vmat"]);
        // A folder of that name is not a shell.
        assert_eq!(all(&scene(&model(&BONES, &[triangle("a", "outline/a.vmat", 0), triangle("b", "m/b.vmat", 0)], &[]))).len(), 2);
    }

    #[test]
    fn only_the_finest_level_of_detail_is_drawn() {
        let far = Triangle { lods: 2, ..triangle("far", "m/far.vmat", 0) };
        let both = Triangle { lods: 3, ..triangle("both", "m/both.vmat", 0) };
        let s = scene(&model(&BONES, &[triangle("near", "m/near.vmat", 0), far, both], &[]));
        assert_eq!(s.parts().map(|p| p.material.as_str()).collect::<Vec<_>>(), ["m/near.vmat", "m/both.vmat"]);
    }

    #[test]
    fn a_model_that_draws_nothing_is_only_bones() {
        let s = scene(&model(&BONES, &[], &[]));
        let g = gltf::Gltf::from_slice(&s.glb(&Nothing, 64).unwrap()).unwrap();
        assert_eq!((g.document.meshes().count(), g.document.nodes().count(), s.stats(3).clips), (0, 3, 3));
    }

    #[test]
    fn damage_in_bones_and_triangles_is_an_error() {
        let looped = model(&[("a", 1, [0.0; 3]), ("b", 0, [0.0; 3])], &[triangle("m", "m/a.vmat", 0)], &[]);
        let past = model(&BONES, &[Triangle { index: [0, 1, 9], ..triangle("m", "m/a.vmat", 0) }], &[]);
        for file in [looped, past] {
            assert!(crate::model_to_glb(&file, &Nothing, 64).is_err());
        }
    }

    #[test]
    fn a_tangent_turns_its_sign() {
        let mut s = crate::testing::ball(2, 3);
        let p = &mut s.groups[0].parts[0];
        p.tangents = vec![[1.0, 0.0, 0.0, 1.0]; p.positions.len()];
        p.tangents[1][3] = -1.0;
        let g = gltf::Gltf::from_slice(&s.glb(&Nothing, 64).unwrap()).unwrap();
        let p = g.document.meshes().next().unwrap().primitives().next().unwrap();
        let shown: Vec<[f32; 4]> = p.reader(|_| g.blob.as_deref()).read_tangents().unwrap().take(2).collect();
        assert_eq!(shown, [[1.0, 0.0, 0.0, -1.0], [1.0, 0.0, 0.0, 1.0]]);
    }

    #[test]
    fn a_second_uv_set_is_written_where_a_material_lies_by_it() {
        let mut s = crate::testing::ball(2, 3);
        let shown = |s: &Scene, flag| {
            let vmat = material("pbr.vfx", &[("F_SECONDARY_UV", flag), ("g_bUseSecondaryUvForAmbientOcclusion1", 1)], &[], &[], &[]);
            let g = gltf::Gltf::from_slice(&s.glb(&One(vmat), 64).unwrap()).unwrap();
            let p = g.document.meshes().next().unwrap().primitives().next().unwrap();
            let uv: Option<Vec<[f32; 2]>> = p.reader(|_| g.blob.as_deref()).read_tex_coords(1).map(|t| t.into_f32().collect());
            uv
        };
        let first = s.groups[0].parts[0].uv0.clone();
        assert_eq!(shown(&s, 1), Some(first.clone()));
        let second: Vec<[f32; 2]> = first.iter().map(|[u, v]| [v + 2.0, *u]).collect();
        s.groups[0].parts[0].uv1 = second.clone();
        assert_eq!((shown(&s, 1), shown(&s, 0)), (Some(second), None));
    }

    #[test]
    fn four_bones_are_kept_and_sum_to_one() {
        let (j, w) = strongest(&[3, 3, 5, 6, 7, 8], &[0.1, 0.2, 0.05, 0.3, 0.25, 0.1]);
        assert_eq!(j, [3, 6, 7, 8]);
        assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-6 && w[0] > w[2]);
        assert_eq!(strongest(&[4, 1], &[0.0, 0.0]), ([4, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));
        assert_eq!(strongest(&[4, 1], &[0.0, 0.5]), ([1, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));
    }

    #[test]
    fn colours_are_written_only_for_materials_that_use_them() {
        let file = model(&BONES, &[Triangle { color: [255, 0, 188, 128], ..triangle("a", "m/a.vmat", 0) }], &[]);
        let shown = |shader: &str, ints: &[(&str, i64)], floats: &[(&str, f32)]| {
            let glb = scene(&file).glb(&One(material(shader, ints, floats, &[], &[])), 64).unwrap();
            let g = gltf::Gltf::from_slice(&glb).unwrap();
            let p = g.document.meshes().next().unwrap().primitives().next().unwrap();
            let c = p.reader(|_| g.blob.as_deref()).read_colors(0).map(|c| c.into_rgba_f32().next().unwrap());
            c.map(|c| c.map(|x| (x * 100.0).round() / 100.0))
        };
        assert_eq!(shown("pbr.vfx", &[("g_bMaskVertexColorTint1", 1)], &[]), None);
        // 188 of 255 in sRGB is 0.5 of the light.
        assert_eq!(shown("pbr.vfx", &[("F_VERTEX_COLOR", 1)], &[]), Some([1.0, 0.0, 0.5, 1.0]));
        assert_eq!(shown("pbr.vfx", &[("F_PAINT_VERTEX_COLORS", 1), ("F_ALPHA_TEST", 1)], &[]), Some([1.0, 0.0, 0.5, 0.5]));
        assert_eq!(shown("pbr.vfx", &[("F_VERTEX_COLOR", 1)], &[("g_fVertexColorStrength1", 0.5)]), Some([1.0, 0.5, 0.75, 1.0]));
        // Alpha is how strong the tint is, not how clear the wall is.
        assert_eq!(shown("environment_simple.vfx", &[], &[]), Some([1.0, 0.5, 0.75, 1.0]));
        assert_eq!(shown("generic.vfx", &[("F_VERTEX_COLOR", 1)], &[]), None);
        assert_eq!(shown("generic.vfx", &[("F_PAINT_VERTEX_COLORS", 1)], &[]), Some([1.0, 0.0, 0.5, 1.0]));
        assert_eq!(shown("zipline.vfx", &[("F_VERTEX_COLOR", 1)], &[]), None);
    }

    #[test]
    fn a_solid_outline_gets_the_painted_colour_as_it_is() {
        let file = model(&BONES, &[Triangle { color: [255, 0, 188, 128], ..triangle("a", "m/a.vmat", 0) }], &[]);
        let shown = |more: &[(&str, i64)], share: f32| {
            let ints = [&[("F_USE_NPR_LIGHTING", 1), ("F_SOLID_COLOR_OUTLINE", 1)][..], more].concat();
            let floats = [("g_fVertexColorStrength1", 0.5), ("g_fSolidOutlineVertexColorTint1", share)];
            let glb = scene(&file).glb(&One(material("pbr.vfx", &ints, &floats, &[], &[])), 64).unwrap();
            let g = gltf::Gltf::from_slice(&glb).unwrap();
            let p = g.document.meshes().next().unwrap().primitives().next().unwrap();
            let c = p.reader(|_| g.blob.as_deref()).read_colors(1).map(|c| c.into_rgba_f32().next().unwrap());
            c.map(|c| c.map(|x| (x * 100.0).round() / 100.0))
        };
        // Neither the strength of the paint nor an opaque surface changes it.
        assert_eq!(shown(&[("F_VERTEX_COLOR", 1)], 0.5), Some([1.0, 0.0, 0.5, 0.5]));
        assert_eq!(shown(&[("F_VERTEX_COLOR", 1)], 0.0), None);
        assert_eq!(shown(&[], 0.5), None);
    }
}
