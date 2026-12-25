//! What the preview shows of chosen game models, as numbers. `DF_WRITE_PINS=1` writes them anew.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "a test")]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use dl_preview::{ClipKind, FileResolver, ModelSession};
use serde_json::{json, Map, Value};

mod game;
use game::{accessor, chunks, Game};

/// Model and why it is here.
const MODELS: &[(&str, &str)] = &[
    ("models/heroes_wip/ratking/ratking_minion_nibbler.vmdl_c", "recorded scenarios, painted"),
    ("models/heroes_staging/haze/haze.vmdl_c", "hero, body groups"),
    ("models/heroes_staging/digger/digger.vmdl_c", "hero, recorded scenario"),
    ("models/heroes_wip/abrams/abrams.vmdl_c", "largest embedded animations"),
    ("models/heroes_staging/viscous/viscous.vmdl_c", "a ball that is not shown"),
    ("models/heroes_staging/viscous/viscous_inflated.vmdl_c", "only the ball"),
    ("models/heroes_wip/familiar/familiar.vmdl_c", "body groups"),
    ("models/heroes_staging/kelvin_v2/kelvin.vmdl_c", "bones in capitals"),
    ("models/heroes_staging/shiv/shiv.vmdl_c", "a noisy normal picture"),
    ("models/heroes_staging/ghost/ghost.vmdl_c", "sheen"),
    ("models/heroes_wip/geist/geist.vmdl_c", "painted hair"),
    ("models/props_endgame/amber_hand_avatar/amber_hand_avatar_test.vmdl_c", "another reference pose"),
    ("models/ui/ping_markers/ping_marker_arrow_outline.vmdl_c", "only an outline"),
    ("models/props/container_glass_01.vmdl_c", "glass"),
    ("models/foliage/ivy_wall_01/prop_foliage_ivy_straight_01.vmdl_c", "alpha test, back faces"),
    ("models/props_gameplay/br_wall/br_wall_cylinder.vmdl_c", "translucent, unlit"),
    ("models/props_gameplay/powerup_tomes/powerup_weapon_tome.vmdl_c", "additive"),
    ("models/architecture/arch_apartment_medium_01/arch_apartment_medium_01_wall_street_64_256_01.vmdl_c", "environment_layer"),
    ("models/architecture/arch_apartment_medium_03/arch_apartment_medium_03_mid_corner_90_01.vmdl_c", "environment_blend"),
    ("models/factory/factory_window_384_256_02.vmdl_c", "environment_parallax_layered"),
    ("models/diner/diner_tissue_dispenser_01.vmdl_c", "environment_simple"),
    ("models/broadway/signs/sign_astral_01.vmdl_c", "glows"),
    ("models/weapons/hornet/hornet_trash_drone.vmdl_c", "weapon"),
];

fn round(v: f64, places: i32) -> f64 {
    let k = 10f64.powi(places);
    let r = (v * k).round() / k;
    if r == 0.0 {
        0.0
    } else {
        r
    }
}
fn rounded(v: &[f64], places: i32) -> Value {
    v.iter().map(|x| round(*x, places)).collect::<Vec<_>>().into()
}

type M4 = [[f64; 4]; 4]; // columns

fn mul(a: &M4, b: &M4) -> M4 {
    std::array::from_fn(|c| std::array::from_fn(|r| (0..4).map(|k| a[k][r] * b[c][k]).sum()))
}

fn floats(v: &Value, default: &[f64]) -> Vec<f64> {
    v.as_array().map_or_else(|| default.to_vec(), |a| a.iter().map(|x| x.as_f64().unwrap()).collect())
}

fn local(node: &Value) -> M4 {
    let (t, q, s) = (floats(&node["translation"], &[0.0; 3]), floats(&node["rotation"], &[0.0, 0.0, 0.0, 1.0]), floats(&node["scale"], &[1.0; 3]));
    let [x, y, z, w] = q[..] else { panic!("a rotation of four") };
    [
        [(1.0 - 2.0 * (y * y + z * z)) * s[0], 2.0 * (x * y + z * w) * s[0], 2.0 * (x * z - y * w) * s[0], 0.0],
        [2.0 * (x * y - z * w) * s[1], (1.0 - 2.0 * (x * x + z * z)) * s[1], 2.0 * (y * z + x * w) * s[1], 0.0],
        [2.0 * (x * z + y * w) * s[2], 2.0 * (y * z - x * w) * s[2], (1.0 - 2.0 * (x * x + y * y)) * s[2], 0.0],
        [t[0], t[1], t[2], 1.0],
    ]
}

/// Name and model-space place of every joint, in skin order.
fn bones(j: &Value) -> Vec<(String, [f64; 3])> {
    let nodes = j["nodes"].as_array().map_or(&[][..], Vec::as_slice);
    let mut parent = BTreeMap::new();
    for (i, n) in nodes.iter().enumerate() {
        for c in n["children"].as_array().into_iter().flatten() {
            parent.insert(c.as_u64().unwrap() as usize, i);
        }
    }
    let joints: Vec<usize> = j["skins"][0]["joints"].as_array().into_iter().flatten().map(|x| x.as_u64().unwrap() as usize).collect();
    let set: BTreeSet<usize> = joints.iter().copied().collect();
    joints
        .iter()
        .map(|&at| {
            let mut m = local(&nodes[at]);
            let mut up = parent.get(&at).copied().filter(|p| set.contains(p));
            while let Some(p) = up {
                m = mul(&local(&nodes[p]), &m);
                up = parent.get(&p).copied().filter(|p| set.contains(p));
            }
            (nodes[at]["name"].as_str().unwrap().to_string(), [m[3][0], m[3][1], m[3][2]])
        })
        .collect()
}

/// Size and mean colour of a picture.
fn picture(j: &Value, bin: &[u8], texture: &Value) -> Value {
    let image = &j["images"][j["textures"][texture.as_u64().unwrap() as usize]["source"].as_u64().unwrap() as usize];
    let view = &j["bufferViews"][image["bufferView"].as_u64().unwrap() as usize];
    let at = view["byteOffset"].as_u64().unwrap_or(0) as usize;
    let img = image::load_from_memory(&bin[at..at + view["byteLength"].as_u64().unwrap() as usize]).unwrap().to_rgba8();
    let mut sum = [0f64; 4];
    img.pixels().for_each(|p| (0..4).for_each(|k| sum[k] += f64::from(p.0[k])));
    let n = f64::from(img.width()) * f64::from(img.height());
    json!([img.width(), img.height(), sum.map(|s| (s / n).round())])
}

fn material(j: &Value, bin: &[u8], m: &Value) -> Value {
    let mut out = Map::new();
    let pbr = &m["pbrMetallicRoughness"];
    out.insert("alpha".into(), m.get("alphaMode").cloned().unwrap_or("OPAQUE".into()));
    if m["alphaMode"] == "MASK" {
        out.insert("cutoff".into(), json!(round(m["alphaCutoff"].as_f64().unwrap_or(0.5), 3)));
    }
    out.insert("double".into(), m.get("doubleSided").cloned().unwrap_or(false.into()));
    out.insert("color".into(), rounded(&floats(&pbr["baseColorFactor"], &[1.0; 4]), 3));
    out.insert("metal".into(), json!(round(pbr["metallicFactor"].as_f64().unwrap_or(1.0), 3)));
    out.insert("rough".into(), json!(round(pbr["roughnessFactor"].as_f64().unwrap_or(1.0), 3)));
    out.insert("glow".into(), rounded(&floats(&m["emissiveFactor"], &[0.0; 3]), 3));
    let mut pictures = Map::new();
    for (name, t) in [
        ("color", &pbr["baseColorTexture"]),
        ("metal and rough", &pbr["metallicRoughnessTexture"]),
        ("normal", &m["normalTexture"]),
        ("occlusion", &m["occlusionTexture"]),
        ("glow", &m["emissiveTexture"]),
    ] {
        if t.is_object() {
            pictures.insert(name.into(), picture(j, bin, &t["index"]));
        }
    }
    let mut extensions = Map::new();
    for (name, e) in m["extensions"].as_object().into_iter().flatten() {
        let mut values = Map::new();
        for (k, v) in e.as_object().into_iter().flatten() {
            if v.is_object() {
                pictures.insert(format!("{name} {k}"), picture(j, bin, &v["index"]));
            } else if v.is_array() {
                values.insert(k.clone(), rounded(&floats(v, &[]), 3));
            } else {
                values.insert(k.clone(), json!(round(v.as_f64().unwrap(), 3)));
            }
        }
        extensions.insert(name.clone(), values.into());
    }
    // What the character shading reads, under whichever name it is kept.
    if let Some(x) = m["extras"].as_object().and_then(|o| o.values().next()) {
        for slot in ["g_tNprOutlineMask", "g_tTintMaskRimLightMask", "g_tNprTransmissiveColor", "g_tGlass"] {
            if !x["textures"][slot].is_null() {
                pictures.insert(slot.into(), picture(j, bin, &x["textures"][slot]));
            }
        }
        for name in ["F_USE_NPR_LIGHTING", "F_DISABLE_NPR_OUTLINE", "F_NO_SPECULAR_AT_FULL_ROUGHNESS"] {
            if let Some(v) = x["ints"].get(name) {
                out.insert(name.into(), v.clone());
            }
        }
        for name in ["g_flSelfIllumFresnelMaskExponent1", "g_flAlphaAnglePower1"] {
            if let Some(v) = x["floats"][name].as_f64() {
                out.insert(name.into(), json!(round(v, 3)));
            }
        }
        for name in [
            "g_flOverrideNprOutlineThickness1",
            "g_flSelfIllumAlbedoFactor1",
            "seen through",
            "TextureNprOutlineMask1",
            "TextureRimLightMask1",
            "g_vSelfIllumFresnelMaskTint1",
            "g_vSelfIllumFresnelMaskRange1",
        ] {
            if x["vectors"][name].is_array() {
                out.insert(name.into(), rounded(&floats(&x["vectors"][name], &[]), 3));
            }
        }
    }
    out.insert("extensions".into(), extensions.into());
    out.insert("pictures".into(), pictures.into());
    out.into()
}

fn shown(glb: &[u8]) -> Value {
    let (j, bin) = chunks(glb);
    // The parser takes no scene without nodes, which the format allows.
    if j["scenes"][0]["nodes"].is_array() {
        gltf::Gltf::from_slice(glb).expect("a valid glb");
    }
    let bones = bones(&j);
    let (mut triangles, mut low, mut high) = (0, [f64::MAX; 3], [f64::MIN; 3]);
    let mut painted: BTreeMap<String, (f64, [f64; 4])> = BTreeMap::new();
    for m in j["meshes"].as_array().into_iter().flatten() {
        for p in m["primitives"].as_array().unwrap() {
            triangles += j["accessors"][p["indices"].as_u64().unwrap() as usize]["count"].as_u64().unwrap() / 3;
            let a = &p["attributes"];
            // Only the corners of triangles: a reader may keep vertices nothing uses.
            let positions = accessor(&j, bin, &a["POSITION"]);
            let used: BTreeSet<usize> = accessor(&j, bin, &p["indices"]).iter().map(|i| i[0] as usize).collect();
            for v in used.iter().map(|&i| &positions[i]) {
                for k in 0..3 {
                    low[k] = low[k].min(v[k]);
                    high[k] = high[k].max(v[k]);
                }
            }
            if !a["COLOR_0"].is_null() {
                let colors = accessor(&j, bin, &a["COLOR_0"]);
                let name = j["materials"][p["material"].as_u64().unwrap() as usize]["name"].as_str().unwrap().to_string();
                let e = painted.entry(name).or_default();
                for c in used.iter().map(|&i| &colors[i]) {
                    e.0 += 1.0;
                    (0..4).for_each(|k| e.1[k] += c[k]);
                }
            }
        }
    }
    let used: BTreeSet<u64> =
        j["meshes"].as_array().into_iter().flatten().flat_map(|m| m["primitives"].as_array().unwrap()).filter_map(|p| p["material"].as_u64()).collect();
    let materials: Map<String, Value> =
        used.iter().map(|&i| &j["materials"][i as usize]).map(|m| (m["name"].as_str().unwrap().to_string(), material(&j, bin, m))).collect();
    json!({
        "bones": bones.iter().map(|b| b.0.as_str()).collect::<Vec<_>>(),
        "places": bones.iter().flat_map(|b| b.1).map(|x| round(x, 3)).collect::<Vec<_>>(),
        "triangles": triangles,
        "bounds": if triangles > 0 { rounded(&[low, high].concat(), 3) } else { json!([]) },
        "painted": painted.into_iter().map(|(k, (n, c))| (k, rounded(&c.map(|x| x / n), 2))).collect::<Map<_, _>>(),
        "materials": materials,
    })
}

/// Bones moved, and the first, middle and last pose of every ninth of them.
fn played(s: &ModelSession, src: &Game, index: usize) -> Option<Value> {
    let c = s.clip_glb(index, src).ok()?;
    let (j, bin) = chunks(&c.glb);
    let mut tracks: BTreeMap<&str, BTreeMap<&str, Vec<Vec<f64>>>> = BTreeMap::new();
    let a = &j["animations"][0];
    for ch in a["channels"].as_array().unwrap() {
        let node = j["nodes"][ch["target"]["node"].as_u64().unwrap() as usize]["name"].as_str().unwrap();
        let sampler = &a["samplers"][ch["sampler"].as_u64().unwrap() as usize];
        tracks.entry(node).or_default().insert(ch["target"]["path"].as_str().unwrap(), accessor(&j, bin, &sampler["output"]));
    }
    let mut poses = Map::new();
    for (name, channels) in tracks.iter().step_by(9) {
        let mut rows = Map::new();
        for (path, rows_) in channels {
            let n = rows_.len();
            let frames: Vec<f64> = [0, n / 2, n - 1]
                .iter()
                .flat_map(|&f| {
                    let r = &rows_[f];
                    // Both signs of a quaternion are one rotation.
                    let flip = *path == "rotation" && *r.iter().max_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap() < 0.0;
                    r.iter().map(move |x| if flip { -x } else { *x }).collect::<Vec<_>>()
                })
                .collect();
            rows.insert((*path).into(), rounded(&frames, if *path == "rotation" { 4 } else { 3 }));
        }
        poses.insert((*name).into(), rows.into());
    }
    let m = &c.info.root_motion;
    let motion: Vec<f64> = [0, m.len() / 2, m.len().saturating_sub(1)].iter().filter_map(|&i| m.get(i)).flatten().map(|x| f64::from(*x)).collect();
    Some(json!({
        "name": c.info.name, "frames": c.info.frames, "fps": round(f64::from(c.info.fps?), 3), "looping": c.info.looping, "additive": c.info.additive,
        "bones": tracks.len(), "poses": poses, "motion": rounded(&motion, 3),
    }))
}

fn facts(src: &Game, path: &str) -> Value {
    let bytes = src.resolve(path).unwrap_or_else(|| panic!("{path} is not in the game"));
    let s = ModelSession::open(&bytes, path, src).unwrap();
    let mut out = shown(&s.glb(src, 256).unwrap());
    let clips = s.clips();
    let middle = |kind: ClipKind| {
        let of: Vec<usize> = clips.iter().filter(|c| c.kind == kind).map(|c| c.index).collect();
        of.get(of.len() / 2).copied()
    };
    let mut plays = Vec::new();
    for i in [middle(ClipKind::Embedded), middle(ClipKind::Loose)].into_iter().flatten() {
        plays.extend(played(&s, src, i));
    }
    let additive = clips.iter().filter(|c| c.kind == ClipKind::Loose).find(|c| s.clip_glb(c.index, src).is_ok_and(|g| g.info.additive == Some(true)));
    plays.extend(additive.and_then(|c| played(&s, src, c.index)));
    let summary = s.summary(src);
    out["clips"] = clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().into();
    out["plays"] = plays.into();
    out["vertices"] = s.stats().vertices.into();
    out["listed"] = summary.materials.iter().map(|m| m.path.as_str()).collect::<Vec<_>>().into();
    out["constraints"] = summary.constraints.len().into();
    out
}

/// How far a number may be off: just over the last place kept.
fn slack(at: &str) -> f64 {
    if at.contains("pictures") {
        1.0
    } else if at.contains("rotation") {
        0.00025
    } else if at.contains("painted") {
        0.011
    } else {
        0.0011
    }
}

/// What differs, by place. `keep` puts the old number back where both say the same.
fn differences(old: &Value, new: &mut Value, at: &str, out: &mut Vec<String>) {
    match (old, new) {
        (Value::Number(a), Value::Number(b)) => {
            if (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() <= if at.contains("triangles") || at.contains("vertices") { 0.0 } else { slack(at) } {
                *b = a.clone();
            } else {
                out.push(format!("{at}: {a} -> {b}"));
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            a.iter().zip(b).enumerate().for_each(|(i, (a, b))| differences(a, b, &format!("{at}[{i}]"), out))
        }
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in a {
                match b.get_mut(k) {
                    Some(n) => differences(v, n, &format!("{at}/{k}"), out),
                    None => out.push(format!("{at}/{k}: gone")),
                }
            }
            out.extend(b.keys().filter(|k| !a.contains_key(*k)).map(|k| format!("{at}/{k}: new")));
        }
        (a, b) if a == b => {}
        (Value::Array(a), Value::Array(b)) => out.push(format!("{at}: {} items -> {}", a.len(), b.len())),
        (a, b) => out.push(format!("{at}: {a} -> {b}")),
    }
}

/// Objects over lines, lists on one.
fn text(v: &Value, depth: usize, out: &mut String) {
    match v {
        Value::Object(o) if !o.is_empty() => {
            out.push_str("{\n");
            for (i, (k, v)) in o.iter().enumerate() {
                out.push_str(&format!("{}{}: ", " ".repeat(depth + 1), Value::from(k.as_str())));
                text(v, depth + 1, out);
                out.push_str(if i + 1 < o.len() { ",\n" } else { "\n" });
            }
            out.push_str(&format!("{}}}", " ".repeat(depth)));
        }
        Value::Array(a) if a.iter().any(Value::is_object) => {
            out.push('[');
            for (i, v) in a.iter().enumerate() {
                out.push_str(if i > 0 { ", " } else { "" });
                text(v, depth, out);
            }
            out.push(']');
        }
        v => out.push_str(&v.to_string()),
    }
}

#[test]
#[ignore = "reads the installed game"]
fn the_preview_shows_what_it_showed() {
    let Some(src) = Game::open() else { return };
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/pins/preview.json");
    let old: Value = std::fs::read(&file).ok().map_or(json!({}), |b| serde_json::from_slice(&b).unwrap());
    let mut now = Map::new();
    std::thread::scope(|scope| {
        let jobs: Vec<_> = MODELS.iter().map(|&(path, _)| (path, scope.spawn(|| facts(&src, path)))).collect();
        now.extend(jobs.into_iter().map(|(path, job)| (path.to_string(), job.join().unwrap())));
    });
    let mut now = Value::from(now);
    let mut found = Vec::new();
    differences(&old, &mut now, "", &mut found);
    for d in &found {
        println!("{d}");
    }
    if std::env::var_os("DF_WRITE_PINS").is_some() {
        let mut out = String::new();
        text(&now, 0, &mut out);
        out.push('\n');
        std::fs::write(&file, out).unwrap();
        return;
    }
    assert!(found.is_empty(), "{} values are not what they were", found.len());
}
