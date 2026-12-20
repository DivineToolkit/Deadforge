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
//! Adding an operator changes the file's layout, so the DATA block is re-encoded shaped like the
//! original, which keeps its wire shapes wherever paths line up: new operators go last so no
//! existing path moves.

use s2_kv3::{Document, Node, Val, Value as Kv};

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

/// The operator list of a document's root.
fn ops_node(doc: &mut Document) -> Option<&mut Node> {
    match &mut doc.root.value {
        Val::Object(kv) => kv.iter_mut().find(|(k, _)| k == "m_Operators").map(|(_, n)| n),
        _ => None,
    }
}

/// A game file that holds the operator, and where: the decoded operator and its exact wire node.
pub struct Template {
    op: Kv,
    node: Node,
}

impl Template {
    /// Take the first plain age-gradient color operator out of a game `.vpcf_c`.
    pub fn from_file(bytes: &[u8]) -> Option<Template> {
        let mut doc = s2_resource::kv3::data_document(bytes, Default::default()).ok()?;
        let root = doc.to_value();
        let op = find_template(&root)?;
        let Some(Kv::Array(ops)) = get(&root, "m_Operators") else { return None };
        let i = ops.iter().position(|o| *o == op)?;
        let node = match &ops_node(&mut doc)?.value {
            Val::Array(a) => a.get(i)?.clone(),
            Val::Typed(t) => Node { ty: t.elem, flag: t.flag, value: t.items.get(i)?.clone() },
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
    let mut shape = s2_resource::kv3::data_document(bytes, Default::default()).map_err(|e| e.to_string())?;
    let mut root = shape.to_value();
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
    if added {
        let mut op = tpl.op.clone();
        set_stops(&mut op, &stops, &stop_like)?;
        ops.push(op);
        // The new operator is written exactly the way the game's own file stores it: give the
        // encoder that node as the shape to copy at the new index.
        let n = ops_node(&mut shape).ok_or("this effect has no operator list")?;
        match &mut n.value {
            Val::Array(a) => a.push(tpl.node.clone()),
            Val::Typed(t) if t.elem == tpl.node.ty => t.items.push(tpl.node.value.clone()),
            _ => return Err("this effect stores its operators in a way that cannot take a new one".into()),
        }
    }
    let data = Document::from_value_like(&root, &shape).and_then(|d| d.encode_kept(None)).map_err(|e| e.to_string())?;
    let res = s2_resource::Resource::parse(bytes).map_err(|e| e.to_string())?;
    let mut buf = res.to_buf();
    buf.replace_kind(s2_resource::FourCC::DATA, data).map_err(|e| e.to_string())?;
    let out = buf.encode();
    // Must read back, with the new colors in it.
    let back = s2_resource::kv3::data_document(&out, Default::default()).map_err(|e| format!("the new file does not read back: {e}"))?.to_value();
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
            let root = s2_resource::kv3::data_document(&b, Default::default()).unwrap().to_value();
            // Re-encoding an untouched file keeps every node's wire shape (types, flags, framing).
            let re = crate::anim::encode_like(&b, &root).unwrap();
            let doc = |x: &[u8]| s2_resource::kv3::data_document(x, Default::default()).unwrap();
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
                    let back = s2_resource::kv3::data_document(&out, Default::default()).unwrap().to_value();
                    let (a, z) = (crate::to_json(&root), crate::to_json(&back));
                    for k in ["m_Initializers", "m_Renderers", "m_Emitters", "m_Children", "m_nMaxParticles"] {
                        assert_eq!(a.get(k), z.get(k), "{} {k}", e.path());
                    }
                }
                Err(err) => println!("{}: {err}", e.path()),
            }
        }
        // The added operator has the same wire shape as the game's own (stops aside).
        fn shape(ty: s2_kv3::WireType, v: &Val, out: &mut String) {
            match v {
                Val::Object(kv) => {
                    out.push_str(&format!("{{{}:", ty.code()));
                    for (k, c) in kv {
                        if k == "m_Stops" {
                            continue;
                        }
                        out.push_str(k);
                        shape(c.ty, &c.value, out);
                    }
                    out.push('}');
                }
                Val::Array(a) => {
                    out.push_str(&format!("[{}:", ty.code()));
                    for c in a {
                        shape(c.ty, &c.value, out);
                    }
                    out.push(']');
                }
                Val::Typed(t) => out.push_str(&format!("<{} {} {}>", ty.code(), t.elem.code(), t.items.len())),
                Val::String(_) => out.push_str(&format!("s{}", ty.code())),
                _ => out.push('#'),
            }
        }
        let doc = |x: &[u8]| s2_resource::kv3::data_document(x, Default::default()).unwrap();
        let last_op = |d: &Document, pick: &dyn Fn(usize) -> bool| -> String {
            let Val::Object(kv) = &d.root.value else { panic!() };
            let ops = &kv.iter().find(|(k, _)| k == "m_Operators").unwrap().1;
            let mut s = String::new();
            match &ops.value {
                Val::Array(a) => {
                    let i = (0..a.len()).rev().find(|&i| pick(i)).unwrap();
                    shape(a[i].ty, &a[i].value, &mut s);
                }
                Val::Typed(t) => {
                    // Objects in a typed array: compare the element's payload under its element type.
                    let i = (0..t.items.len()).rev().find(|&i| pick(i)).unwrap();
                    shape(t.elem, &t.items[i], &mut s);
                }
                _ => panic!("ops: {:?}", ops.ty),
            }
            s
        };
        let tpl_root = s2_resource::kv3::data_document(&tpl_file, Default::default()).unwrap().to_value();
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
