//! "Temperature" colors: give every particle of an effect a color that changes over its life
//! (white-hot, then yellow, orange, red, dark), the way the game's own effects do it.
//!
//! Deadlock does this with one operator: `C_OP_SetVec` writing the particle color from a
//! gradient (`PVEC_TYPE_FLOAT_INTERP_GRADIENT`) read at the particle's normalized age. Over
//! two thousand of the game's effects use exactly this. An effect that already has such an
//! operator gets its stops replaced; one that has none gets a copy of the game's own operator
//! (a template taken from a game file, so every field has the game's types) added at the end
//! of its operators, so it decides the final color.
//!
//! Adding an operator changes the file's layout, so the DATA block is re-encoded (morphic's
//! `kv3::encode_v5_like`, which keeps the original's wire shapes wherever paths line up:
//! new operators go last so no existing path moves).

use morphic::kv3::Value as Kv;

/// One color of the gradient: `pos` 0..=1 over the particle's life, `rgb` 0..=255.
#[derive(Debug, Clone, Copy, serde::Deserialize, serde::Serialize)]
pub struct Stop {
    pub pos: f64,
    pub rgb: [u8; 3],
}

fn get<'a>(v: &'a Kv, k: &str) -> Option<&'a Kv> {
    match v {
        Kv::Object(p) => p.iter().find(|(n, _)| n == k).map(|(_, v)| v),
        _ => None,
    }
}
fn get_mut<'a>(v: &'a mut Kv, k: &str) -> Option<&'a mut Kv> {
    match v {
        Kv::Object(p) => p.iter_mut().find(|(n, _)| n == k).map(|(_, v)| v),
        _ => None,
    }
}
fn str_of<'a>(v: Option<&'a Kv>) -> Option<&'a str> {
    match v {
        Some(Kv::String(s)) => Some(s.as_str()),
        _ => None,
    }
}
fn num_of(v: Option<&Kv>) -> Option<f64> {
    match v? {
        Kv::Int(i) => Some(*i as f64),
        Kv::UInt(u) => Some(*u as f64),
        Kv::Double(d) => Some(*d),
        _ => None,
    }
}
/// `x` in the same number type as `like`.
fn num_like(like: &Kv, x: f64) -> Kv {
    match like {
        Kv::Int(_) => Kv::Int(x.round() as i64),
        Kv::UInt(_) => Kv::UInt(x.round().max(0.0) as u64),
        _ => Kv::Double(x),
    }
}

/// A `C_OP_SetVec` that writes the color from a gradient over the particle's normalized age.
pub fn is_age_gradient_op(op: &Kv) -> bool {
    if str_of(get(op, "_class")) != Some("C_OP_SetVec") {
        return false;
    }
    // Output field: absent = color (6).
    if let Some(f) = num_of(get(op, "m_nOutputField")) {
        if f as i64 != 6 {
            return false;
        }
    }
    let Some(iv) = get(op, "m_InputValue") else { return false };
    str_of(get(iv, "m_nType")) == Some("PVEC_TYPE_FLOAT_INTERP_GRADIENT")
        && get(iv, "m_FloatInterp").and_then(|f| str_of(get(f, "m_nType"))) == Some("PF_TYPE_PARTICLE_AGE_NORMALIZED")
        && get(iv, "m_Gradient").and_then(|g| get(g, "m_Stops")).is_some()
}

/// The first age-gradient color operator in a decoded particle file (a template).
pub fn find_template(root: &Kv) -> Option<Kv> {
    let Some(Kv::Array(ops)) = get(root, "m_Operators") else { return None };
    ops.iter()
        .find(|o| {
            is_age_gradient_op(o)
            // A template needs at least one stop to copy the stop's shape from.
            && matches!(get(get(get(o, "m_InputValue").unwrap(), "m_Gradient").unwrap(), "m_Stops"), Some(Kv::Array(s)) if !s.is_empty())
            // The plain kind (linear in age), not one bent by a curve, and not scaled.
            && get(o, "m_InputValue").and_then(|iv| get(iv, "m_FloatInterp")).and_then(|f| str_of(get(f, "m_nMapType"))) != Some("PF_MAP_TYPE_CURVE")
            && str_of(get(o, "m_nSetMethod")).map_or(true, |m| !m.contains("SCALE"))
        })
        .cloned()
}

/// Replace the stops of an age-gradient operator, copying the shape of its first stop
/// (or of `stop_like` when it has none).
fn set_stops(op: &mut Kv, stops: &[Stop], stop_like: &Kv) -> Result<(), String> {
    let iv = get_mut(op, "m_InputValue").ok_or("operator has no input")?;
    let g = get_mut(iv, "m_Gradient").ok_or("operator has no gradient")?;
    let Some(Kv::Array(list)) = get_mut(g, "m_Stops") else { return Err("gradient has no stops".into()) };
    let like = list.first().cloned().unwrap_or_else(|| stop_like.clone());
    let mut out = Vec::with_capacity(stops.len());
    for s in stops {
        let mut st = like.clone();
        if let Some(Kv::Array(c)) = get_mut(&mut st, "m_Color") {
            for (i, ch) in c.iter_mut().enumerate().take(3) {
                *ch = num_like(ch, s.rgb[i] as f64);
            }
            // An alpha channel, when the stop has one, stays fully opaque.
            if let Some(a) = c.get_mut(3) {
                *a = num_like(a, 255.0);
            }
        } else {
            return Err("stop has no color".into());
        }
        if let Some(p) = get_mut(&mut st, "m_flPosition") {
            *p = num_like(p, s.pos.clamp(0.0, 1.0));
        }
        out.push(st);
    }
    *list = out;
    Ok(())
}

/// The operator list of a lossless document's root.
fn ops_node(doc: &mut morphic::kv3::Document) -> Option<&mut morphic::kv3::Node> {
    match &mut doc.root.val {
        morphic::kv3::Val::Object(kv) => kv.iter_mut().find(|(k, _)| k == "m_Operators").map(|(_, n)| n),
        _ => None,
    }
}

/// A game file that holds the operator, and where: the decoded operator and its exact wire node.
pub struct Template {
    op: Kv,
    node: morphic::kv3::Node,
}

impl Template {
    /// Take the first plain age-gradient color operator out of a game `.vpcf_c`.
    pub fn from_file(bytes: &[u8]) -> Option<Template> {
        let root = morphic::decode_kv3_resource(bytes).ok()?;
        let op = find_template(&root)?;
        let Some(Kv::Array(ops)) = get(&root, "m_Operators") else { return None };
        let i = ops.iter().position(|o| *o == op)?;
        let res = s2_resource::Resource::parse(bytes).ok()?;
        let mut doc = morphic::kv3::decode_lossless(res.data().ok()?).ok()?;
        let n = ops_node(&mut doc)?;
        let node = match &n.val {
            morphic::kv3::Val::Array(a) => a.get(i)?.clone(),
            morphic::kv3::Val::Typed { sub, sub_flag, items } => morphic::kv3::Node { tag: *sub, flag: *sub_flag, val: items.get(i)?.clone() },
            _ => return None,
        };
        Some(Template { op, node })
    }
}

/// Give the particles of `bytes` (a `.vpcf_c`) a color over their life from `stops`.
/// Returns the new file and whether an operator was added (false = an existing one changed).
pub fn heat_vpcf(bytes: &[u8], stops: &[Stop], tpl: &Template) -> Result<(Vec<u8>, bool), String> {
    if stops.len() < 2 {
        return Err("pick at least two colors".into());
    }
    let mut stops = stops.to_vec();
    stops.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    let mut root = morphic::decode_kv3_resource(bytes).map_err(|e| e.to_string())?;
    let stop_like = get(get(get(&tpl.op, "m_InputValue").ok_or("bad template")?, "m_Gradient").ok_or("bad template")?, "m_Stops")
        .and_then(|s| match s {
            Kv::Array(a) => a.first().cloned(),
            _ => None,
        })
        .ok_or("template has no stop")?;
    let ops = match get_mut(&mut root, "m_Operators") {
        Some(Kv::Array(ops)) => ops,
        _ => return Err("this part of the effect has no operators to add colors to".into()),
    };
    let mut changed = 0;
    for op in ops.iter_mut().filter(|o| is_age_gradient_op(o)) {
        set_stops(op, &stops, &stop_like)?;
        changed += 1;
    }
    let added = changed == 0;
    let res = s2_resource::Resource::parse(bytes).map_err(|e| e.to_string())?;
    let mut shape = morphic::kv3::decode_lossless(res.data().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if added {
        let mut op = tpl.op.clone();
        set_stops(&mut op, &stops, &stop_like)?;
        ops.push(op);
        // The new operator is written exactly the way the game's own file stores it: give the
        // encoder that node as the shape to copy at the new index.
        let n = ops_node(&mut shape).ok_or("this effect has no operator list")?;
        match &mut n.val {
            morphic::kv3::Val::Array(a) => a.push(tpl.node.clone()),
            morphic::kv3::Val::Typed { sub, items, .. } if *sub == tpl.node.tag => items.push(tpl.node.val.clone()),
            _ => return Err("this effect stores its operators in a way that cannot take a new one".into()),
        }
    }
    let data = morphic::kv3::encode_v5_like(&root, &shape).map_err(|e| e.to_string())?;
    let mut buf = res.to_buf();
    buf.replace_kind(s2_resource::FourCC::DATA, data).map_err(|e| e.to_string())?;
    let out = buf.encode();
    // Must read back, with the new colors in it.
    let back = morphic::decode_kv3_resource(&out).map_err(|e| format!("the new file does not read back: {e}"))?;
    let Some(Kv::Array(bops)) = get(&back, "m_Operators") else { return Err("the new file lost its operators".into()) };
    if !bops.iter().any(is_age_gradient_op) {
        return Err("the new file does not hold the colors".into());
    }
    Ok((out, added))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Set DF_GAME_VPK to the game's pak01_dir.vpk to run.
    #[test]
    fn heat_on_game_effects() {
        let Ok(game) = std::env::var("DF_GAME_VPK") else { return };
        let v = s2_vpk::VpkArchive::open(&game).unwrap();
        let read = |p: &str| v.read(v.entries().iter().find(|e| e.path() == p).unwrap()).unwrap();
        let tpl_file = read("particles/abilities/abrams/abrams_anim_leap_inair_sphere.vpcf_c");
        let tpl = Template::from_file(&tpl_file).expect("template");
        // Re-encoding an untouched file gives the same bytes back.
        let stops = [
            Stop { pos: 0.0, rgb: [255, 255, 230] },
            Stop { pos: 0.3, rgb: [255, 200, 40] },
            Stop { pos: 0.6, rgb: [255, 90, 0] },
            Stop { pos: 1.0, rgb: [90, 10, 0] },
        ];
        let mut tried = 0;
        let (mut ok, mut same) = (0, 0);
        for e in v.entries() {
            if !e.path().starts_with("particles/abilities/") || !e.path().ends_with(".vpcf_c") {
                continue;
            }
            tried += 1;
            if tried > 300 {
                break;
            }
            let b = v.read(e).unwrap();
            let root = morphic::decode_kv3_resource(&b).unwrap();
            // Re-encoding an untouched file keeps every node's wire shape (tags, flags, framing).
            let re = crate::anim::encode_like(&b, &crate::data_document(&b, None).unwrap().to_value()).unwrap();
            let doc = |x: &[u8]| morphic::kv3::decode_lossless(s2_resource::Resource::parse(x).unwrap().data().unwrap()).unwrap();
            let (d0, d1) = (doc(&b), doc(&re));
            if d0.root == d1.root {
                same += 1;
            } else if same < 3 {
                println!("{}: wire shape differs after re-encode", e.path());
            }
            match heat_vpcf(&b, &stops, &tpl) {
                Ok((out, _)) => {
                    ok += 1;
                    // Everything else reads back the same.
                    let back = morphic::decode_kv3_resource(&out).unwrap();
                    let (a, z) = (crate::to_json(&root), crate::to_json(&back));
                    for k in ["m_Initializers", "m_Renderers", "m_Emitters", "m_Children", "m_nMaxParticles"] {
                        assert_eq!(a.get(k), z.get(k), "{} {k}", e.path());
                    }
                }
                Err(err) => println!("{}: {err}", e.path()),
            }
        }
        // The added operator has the same wire shape as the game's own (stops aside).
        fn shape(n: &morphic::kv3::Node, out: &mut String) {
            use morphic::kv3::Val;
            match &n.val {
                Val::Object(kv) => {
                    out.push_str(&format!("{{{}:", n.tag));
                    for (k, c) in kv {
                        if k == "m_Stops" {
                            continue;
                        }
                        out.push_str(k);
                        shape(c, out);
                    }
                    out.push('}');
                }
                Val::Array(a) => {
                    out.push_str(&format!("[{}:", n.tag));
                    for c in a {
                        shape(c, out);
                    }
                    out.push(']');
                }
                Val::Typed { sub, items, .. } => out.push_str(&format!("<{} {} {}>", n.tag, sub, items.len())),
                Val::String(_) => out.push_str(&format!("s{}", n.tag)),
                _ => out.push('#'),
            }
        }
        let doc = |x: &[u8]| morphic::kv3::decode_lossless(s2_resource::Resource::parse(x).unwrap().data().unwrap()).unwrap();
        let last_op = |d: &morphic::kv3::Document, pick: &dyn Fn(usize) -> bool| -> String {
            let morphic::kv3::Val::Object(kv) = &d.root.val else { panic!() };
            let ops = &kv.iter().find(|(k, _)| k == "m_Operators").unwrap().1;
            let mut s = String::new();
            match &ops.val {
                morphic::kv3::Val::Array(a) => {
                    let i = (0..a.len()).rev().find(|&i| pick(i)).unwrap();
                    shape(&a[i], &mut s);
                }
                morphic::kv3::Val::Typed { sub, items, .. } => {
                    // Objects in a typed array: compare the element's payload as a node of tag `sub`.
                    let i = (0..items.len()).rev().find(|&i| pick(i)).unwrap();
                    let n = morphic::kv3::Node { tag: *sub, flag: None, val: items[i].clone() };
                    shape(&n, &mut s);
                }
                _ => panic!("ops: {}", ops.tag),
            }
            s
        };
        let tpl_root = morphic::decode_kv3_resource(&tpl_file).unwrap();
        let Kv::Array(tops) = get(&tpl_root, "m_Operators").unwrap() else { panic!() };
        let ti = tops.iter().position(|o| is_age_gradient_op(o)).unwrap();
        let want = last_op(&doc(&tpl_file), &|i| i == ti);
        let plain = v.read(v.entries().iter().find(|e| e.path() == "particles/abilities/aoe_silence_cast.vpcf_c").unwrap()).unwrap();
        let (out, added) = heat_vpcf(&plain, &stops, &tpl).unwrap();
        assert!(added);
        let got = last_op(&doc(&out), &|_| true);
        if want != got {
            println!("WANT {want}\nGOT  {got}");
        }
        assert_eq!(want, got, "added operator wire shape");
        println!("tried {} re-encode same shape {} heat ok {}", tried.min(300), same, ok);
        assert!(ok > 250);
    }
}
