use super::*;
use s2_kv3::WireType;
use s2_resource::{FourCC, Resource};

/// The model file with these blocks replaced, or added at the end.
fn rebuild(res: &Resource, put: Vec<(FourCC, Vec<u8>)>) -> R<Vec<u8>> {
    let mut buf = res.to_buf();
    for (kind, data) in put {
        match buf.find(kind) {
            Some(i) => buf.replace(i, data),
            None => buf.push(kind, data).map(|_| ()),
        }
        .map_err(|e| e.to_string())?;
    }
    Ok(buf.encode())
}

const GAME: &str = "C:/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/pak01_dir.vpk";

fn donors(v: &s2_vpk::VpkArchive) -> Vec<Vec<u8>> {
    [
        "models/heroes_wip/geist/geist.vmdl_c",
        "models/heroes_wip/abrams/abrams.vmdl_c",
        "models/heroes_staging/haze/haze.vmdl_c",
        "models/heroes_staging/yamato_v2/yamato.vmdl_c",
    ]
    .iter()
    .filter_map(|p| v.read(v.get(p)?).ok())
    .collect()
}
fn chain(b: &[&str]) -> AddChain {
    serde_json::from_value(serde_json::json!({ "bones": b })).unwrap()
}

#[test]
fn chain_collision_mask() {
    let mut c = chain(&["root", "tip"]);
    assert!(c.collision, "older settings keep body collisions");
    if std::env::var("DF_GAME").is_err() {
        return;
    }
    let v = s2_vpk::VpkArchive::open(GAME).unwrap();
    let b = v.read(v.get("models/heroes_staging/haze/haze.vmdl_c").unwrap()).unwrap();
    let bones = offer(&b).unwrap().bones;
    let tip = bones
        .iter()
        .find(|x| {
            if x.body || x.cloth.is_some() || x.parent < 0 {
                return false;
            }
            let parent = &bones[x.parent as usize];
            !parent.body && parent.cloth.is_none() && parent.pos != x.pos
        })
        .unwrap();
    c.bones = vec![bones[tip.parent as usize].name.clone(), tip.name.clone()];
    let don = donors(&v);
    for (enabled, mask) in [(true, 15), (false, 0)] {
        c.collision = enabled;
        let out = add(&b, std::slice::from_ref(&c), &[], &don, Output::Kept).unwrap();
        let fe = fe_value(&out).unwrap();
        assert_eq!(int(&list(&fe, "m_TreeCollisionMasks")[0]), Some(mask));
        let (_, _, twists) = preview_extras(&out);
        let [(a, b, t, s), (c, d, _, end)] = &twists[twists.len() - 2..] else { panic!("missing twist pair") };
        assert_eq!((*a, *b), (*d, *c));
        assert_eq!((*t, *s, *end), (0.0, 1.0, 1.0));
    }
}

#[test]
fn hash_matches_valve() {
    assert_eq!(name_hash("b0"), 2574596613);
    assert_eq!(name_hash("head"), 1237665725);
    assert_eq!(name_hash("chest"), 627873529);
}

#[test]
fn goal_matches_valve() {
    assert_eq!(goal(0.01).1, 0.0);
    assert_eq!(goal(1.0), (1.0, 0.001));
    for (s, v) in [(0.1, 0.062245548), (0.3, 0.038932323), (0.6, 0.21980101), (0.9, 0.7302165)] {
        assert!((goal(s).1 - v).abs() < 0.001, "{s}: {} vs {v}", goal(s).1);
    }
}

/// DF_ORACLE: a folder of models compiled by Valve's compiler (`x_nocl` without cloth, and
/// `x_one`, `x_two`, `x_cap`... with it). Builds the same cloth on the plain model and compares.
#[test]
fn same_as_valve_compiler() {
    let Ok(dir) = std::env::var("DF_ORACLE") else { return };
    let v = s2_vpk::VpkArchive::open(GAME).unwrap();
    let plain = std::fs::read(format!("{dir}/x_nocl.vmdl_c")).unwrap();
    let mut one = chain(&["a0", "a1", "a2"]);
    (one.stiff_top, one.stiff_tip, one.bend) = (0.1, 0.1, 1.0);
    let mut b = one.clone();
    b.bones = vec!["b0".into(), "b1".into(), "b2".into()];
    let mut jig = chain(&["br"]);
    jig.bones = vec!["br".into()];
    for (name, c) in [("one", vec![one.clone()]), ("two", vec![one.clone(), b]), ("jig1", vec![jig])] {
        let mine = add(&plain, &c, &[], &donors(&v), Output::Kept).unwrap();
        let theirs = std::fs::read(format!("{dir}/x_{name}.vmdl_c")).unwrap();
        let (a, t) = (fe_value(&mine).unwrap(), fe_value(&theirs).unwrap());
        println!("== {name}");
        let Value::Object(tm) = &t else { panic!() };
        for (k, tv) in tm {
            let av = a.get(k);
            if !av.is_some_and(|av| close(av, tv)) {
                println!("  {k}\n    mine  {:?}\n    valve {tv:?}", av);
            }
        }
        let fl = |x: &[u8]| {
            let r = Resource::parse(x).unwrap();
            s2_kv3::decode(r.data().unwrap()).unwrap().to_value().get("m_modelSkeleton").unwrap().get("m_nFlag").cloned()
        };
        assert!(close(&fl(&mine).unwrap(), &fl(&theirs).unwrap()), "bone flags");
        let r = Resource::parse(&mine).unwrap();
        println!("  blocks {:?}", r.blocks().iter().map(|b| b.kind.to_string()).collect::<Vec<_>>());
    }
}
fn close(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| close(x, y)),
        (Value::Object(x), Value::Object(_)) => x.iter().all(|(k, v)| b.get(k).is_some_and(|w| close(v, w))),
        (Value::String(x), Value::String(y)) => x == y,
        _ => (float(a) - float(b)).abs() < 1e-3 * (1.0 + float(b).abs()),
    }
}

/// DF_GAME=1: on every hero, add physics to the first free chains and jiggle bones, and check
/// that everything the model had is still there, pointing at the same nodes.
#[test]
fn every_hero() {
    if std::env::var("DF_GAME").is_err() {
        return;
    }
    let v = s2_vpk::VpkArchive::open(GAME).unwrap();
    let don = donors(&v);
    let (mut ok, mut none, mut bad) = (0, 0, 0);
    for e in v.entries() {
        if !e.path().starts_with("models/heroes") || !e.path().ends_with(".vmdl_c") {
            continue;
        }
        let Ok(b) = v.read(e) else { continue };
        let Ok(o) = offer(&b) else { continue };
        let free = |i: usize| o.bones[i].cloth.is_none() && !o.bones[i].body;
        let kids = |i: usize| -> Vec<usize> { (0..o.bones.len()).filter(|&j| o.bones[j].parent == i as i32).collect() };
        let dist = |a: usize, b: usize| (0..3).map(|k| (o.bones[a].pos[k] - o.bones[b].pos[k]).powi(2)).sum::<f32>().sqrt();
        let mut chains: Vec<AddChain> = vec![];
        let mut seen = HashSet::new();
        for i in 0..o.bones.len() {
            if chains.len() >= 3 || !free(i) || seen.contains(&i) {
                continue;
            }
            let mut c = vec![i];
            while let Some(&n) = kids(*c.last().unwrap()).iter().find(|&&n| free(n) && !seen.contains(&n) && dist(n, *c.last().unwrap()) > 0.1) {
                c.push(n);
            }
            seen.extend(c.iter().copied());
            chains.push(chain(&c.iter().map(|&i| o.bones[i].name.as_str()).collect::<Vec<_>>()));
        }
        if chains.is_empty() {
            none += 1;
            continue;
        }
        let body: Vec<String> = o.body.iter().filter(|x| !x.used).map(|x| x.bone.clone()).collect();
        match add(&b, &chains, &body, &don, Output::Kept) {
            Ok(out) => {
                ok += 1;
                let block = Resource::parse(&out).unwrap();
                let doc = s2_kv3::decode(block.find(FourCC::PHYS).map(|(_, b)| b).unwrap()).unwrap();
                assert!(!doc.has_empty_typed(), "{}: an empty typed list, which the game refuses", e.path());
                // DF_DUMP=<dir>: every few models (and all that had no physics), for Valve's own reader.
                if let Ok(d) = std::env::var("DF_DUMP") {
                    let fresh = Resource::parse(&b).unwrap().find(FourCC::PHYS).map(|(_, b)| b).is_none() || fe_value(&b).is_none();
                    if fresh || ok % 4 == 0 {
                        std::fs::write(format!("{d}/v_{}{ok}.vmdl_c", if fresh { "f" } else { "o" }), &out).unwrap();
                    }
                }
                same_links(&b, &out, e.path());
                assert!(s2_model::Model::parse(&out).is_ok() == s2_model::Model::parse(&b).is_ok(), "{}", e.path());
            }
            Err(x) => {
                bad += 1;
                println!("{}: {x}", e.path());
            }
        }
    }
    println!("ok {ok}, no free bones {none}, refused {bad}");
}

/// Every list of the old physics is still in the new, naming the same nodes.
fn same_links(old: &[u8], new: &[u8], path: &str) {
    let (Some(Value::Object(a)), Some(b)) = (fe_value(old), fe_value(new)) else { return };
    let a = Value::Object(a);
    let names = |f: &Value| -> Vec<String> { list(f, "m_CtrlName").iter().map(|x| text(x).to_string()).collect() };
    let (na, nb) = (names(&a), names(&b));
    fn named(v: &Value, n: &[String], key: &str) -> String {
        match v {
            Value::Object(m) => m.iter().map(|(k, x)| format!("{k}={} ", named(x, n, k))).collect(),
            Value::Array(x) => x.iter().map(|x| named(x, n, key) + ",").collect(),
            Value::Int(_) | Value::UInt(_) if NODE_KEYS.contains(&key) => n.get(int(v).unwrap() as usize).cloned().unwrap_or_else(|| format!("{v:?}")),
            Value::Int(_) | Value::UInt(_) => int(v).unwrap().to_string(),
            v => format!("{v:?}"),
        }
    }
    for k in NODE_LISTS {
        let (x, y) = (list(&a, k), list(&b, k));
        assert!(y.len() >= x.len(), "{path} {k}");
        for (p, q) in x.iter().zip(y) {
            assert_eq!(named(p, &na, ""), named(q, &nb, ""), "{path} {k}");
        }
    }
    for k in NODE_INDEX {
        for (p, q) in list(&a, k).iter().zip(list(&b, k)) {
            assert_eq!(named(p, &na, "nNode"), named(q, &nb, "nNode"), "{path} {k}");
        }
    }
    for k in &["m_InitPose", "m_NodeIntegrator", "m_NodeInvMasses"] {
        for (i, n) in na.iter().enumerate() {
            let j = nb.iter().position(|x| x == n).unwrap();
            assert!(close(&list(&a, k)[i], &list(&b, k)[j]), "{path} {k} {n}");
        }
    }
    // Every name's hash, and the pose of a bone the model already had, agree with how I make them.
    for (i, h) in list(&b, "m_CtrlHash").iter().enumerate() {
        assert_eq!(int(h).unwrap() as u64, name_hash(&nb[i]), "{path} hash {}", nb[i]);
    }
    let sk = Skel::read(&parse(new).unwrap()).unwrap();
    for (i, n) in na.iter().enumerate() {
        if let Ok((p, _)) = pose(&sk, n) {
            let Value::Array(ip) = &list(&a, "m_InitPose")[i] else { continue };
            let d = (0..3).map(|c| (p[c] - float(&ip[c])).abs()).fold(0.0, f64::max);
            if d > 0.1 {
                println!("{path}: {n} pose off by {d:.3}");
            }
        }
    }
    // The fixed nodes come first, and the tree is whole.
    let s = num(&b, "m_nStaticNodes");
    for (i, m) in list(&b, "m_NodeInvMasses").iter().enumerate() {
        assert!((float(m) == 0.0) == (i < s) || float(m) == 0.0, "{path} mass {i}");
    }
    let d = nb.len() - s;
    assert_eq!(list(&b, "m_TreeParents").len(), 2 * d - 1, "{path}");
    assert_eq!(list(&b, "m_TreeChildren").len(), d - 1, "{path}");
}

/// DF_LIST=1: the bones of every hero's main model that could be given physics.
#[test]
fn list_free() {
    if std::env::var("DF_LIST").is_err() {
        return;
    }
    let v = s2_vpk::VpkArchive::open(GAME).unwrap();
    for e in v.entries() {
        let p: Vec<&str> = e.path().split('/').collect();
        if !e.path().starts_with("models/heroes") || p.len() != 4 || p[3].strip_suffix(".vmdl_c") != Some(p[2]) {
            continue;
        }
        let Some(o) = v.read(e).ok().and_then(|b| offer(&b).ok()) else { continue };
        let free: Vec<&str> = o.bones.iter().filter(|b| b.cloth.is_none() && !b.body).map(|b| b.name.as_str()).collect();
        println!("{} body {}: {}", e.path(), o.body.len(), free.join(" "));
    }
}

/// The cloth model of a model file, for the debug dumps.
fn fe_typed(b: &[u8]) -> Option<s2_model::FeModel> {
    parse(b).ok()?.fe_model().ok().flatten()
}

/// Per node of `fe`: name, pinned, inverse mass, force, vertex pull, gravity, damping, radius, friction, mask, rest position.
type NodeRow<'a> = (&'a str, bool, f32, f32, f32, f32, f32, f32, f32, u32, [f32; 3]);

fn node_row(fe: &s2_model::FeModel, i: usize) -> NodeRow<'_> {
    let g = &fe.node_integrator[i];
    let im = fe.node_inv_masses[i];
    let (r, f, m) = (fe.collision_radius(i).unwrap_or(0.0), fe.friction(i).unwrap_or(0.0), fe.collision_mask(i).map_or(0xFFFF, u32::from));
    (
        &fe.ctrl_name[i],
        im <= 0.0,
        im,
        g.animation_force_attraction,
        g.animation_vertex_attraction,
        g.gravity,
        g.point_damping,
        r,
        f,
        m,
        fe.init_pose[i].position,
    )
}

/// DF_SURVEY=1: the numbers Valve gave its own hair and skirts.
#[test]
fn survey_hair_skirt() {
    if std::env::var("DF_SURVEY").is_err() {
        return;
    }
    let v = s2_vpk::VpkArchive::open(GAME).unwrap();
    for e in v.entries() {
        let p: Vec<&str> = e.path().split('/').collect();
        if !e.path().starts_with("models/heroes") || p.len() != 4 || p[3].strip_suffix(".vmdl_c") != Some(p[2]) {
            continue;
        }
        let Some(fe) = v.read(e).ok().and_then(|b| fe_typed(&b)) else { continue };
        for kind in ["hair", "skirt", "coat", "cape", "dress", "tail", "robe", "cloak", "scarf", "jacket"] {
            let ix: Vec<usize> = (0..fe.len())
                .filter(|&i| (std::env::var("DF_SURVEY").unwrap() == "cc") == fe.ctrl_name[i].starts_with('$') && fe.ctrl_name[i].to_lowercase().contains(kind))
                .collect();
            let dy: Vec<usize> = ix.iter().copied().filter(|&i| !node_row(&fe, i).1).collect();
            if dy.is_empty() {
                continue;
            }
            println!("## {} {kind} pinned {} moving {}", p[2], ix.len() - dy.len(), dy.len());
            for &i in &ix {
                let (name, pinned, _, force, vtx, grav, damp, r, f, m, pos) = node_row(&fe, i);
                let links: Vec<String> = fe
                    .rods
                    .iter()
                    .filter(|r| r.node.contains(&(i as u16)))
                    .map(|r| {
                        let o = usize::from(if usize::from(r.node[0]) == i { r.node[1] } else { r.node[0] });
                        format!("{}({:.2},{:.1}-{:.1})", fe.ctrl_name[o], r.relaxation_factor, r.min_dist, r.max_dist)
                    })
                    .collect();
                println!(
                    "{name}{} s{:.2} v{vtx:.4} g{:.2} d{damp:.2} r{r:.1} f{f:.2} m{m:x} z{:.0} | {}",
                    if pinned { "*" } else { "" },
                    force.cbrt(),
                    grav / 360.0,
                    pos[2],
                    links.join(" ")
                );
            }
        }
    }
}

/// DF_SKIRT=1: how Valve links the priest's skirt.
#[test]
fn dump_priest_skirt() {
    if std::env::var("DF_SKIRT").is_err() {
        return;
    }
    let v = s2_vpk::VpkArchive::open(GAME).unwrap();
    for e in v.entries().iter().filter(|e| e.path().ends_with("/priest/priest.vmdl_c")) {
        let b = v.read(e).unwrap();
        let fe = &fe_value(&b).unwrap();
        if let Value::Object(o) = fe {
            for (k, x) in o.iter() {
                if let Value::Array(a) = x {
                    if !a.is_empty() {
                        println!("{k} {}", a.len())
                    }
                }
            }
        }
        for k in ["m_SimdRodsAnim", "m_RodsAnim", "m_Ropes", "m_Rods"] {
            println!("{k}: {:.600}", format!("{:?}", list(fe, k).iter().take(3).collect::<Vec<_>>()));
        }
        let names: Vec<&str> = list(fe, "m_CtrlName").iter().map(text).collect();
        println!("{:?}", names.iter().enumerate().filter(|x| x.1.contains("kirt")).collect::<Vec<_>>());
    }
}

/// DF_VPK=<paks, ;-separated>: list each pak and the models' blocks and references.
#[test]
fn inspect_paks() {
    let Ok(paks) = std::env::var("DF_VPK") else { return };
    for p in paks.split(';') {
        let v = s2_vpk::VpkArchive::open(p).unwrap();
        println!("#### {p}");
        for e in v.entries() {
            let b = match v.read(e) {
                Ok(b) => b,
                Err(x) => {
                    println!("  {} UNREADABLE {x}", e.path());
                    continue;
                }
            };
            println!("  {} {}", e.path(), b.len());
            if e.path().ends_with("vmdl_c") {
                let r = Resource::parse(&b).unwrap();
                println!("     head {:02x?} size field {}", &b[..16], u32::from_le_bytes(b[..4].try_into().unwrap()));
                for x in r.blocks() {
                    println!("     {} {:?} {}", x.kind, x.offset, x.size);
                }
                std::fs::write(
                    format!("{}/{}_{}", std::env::var("DF_OUT").unwrap(), p.rsplit(['/', '\\']).next().unwrap(), e.path().rsplit('/').next().unwrap()),
                    &b,
                )
                .unwrap();
            }
        }
    }
}

/// DF_DIFF="a;b": what differs between two models' PHYS and DATA.
#[test]
fn diff_models() {
    let Ok(x) = std::env::var("DF_DIFF") else { return };
    let (a, b) = x.split_once(';').unwrap();
    let (a, b) = (std::fs::read(a).unwrap(), std::fs::read(b).unwrap());
    fn short(v: &Value) -> String {
        let s = format!("{v:?}");
        s.chars().take(160).collect()
    }
    fn walk(p: &str, a: &Value, b: &Value, n: &mut usize) {
        if *n > 150 || format!("{a:?}") == format!("{b:?}") {
            return;
        }
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                for (k, v) in x.iter() {
                    match get(b, k) {
                        Some(w) => walk(&format!("{p}.{k}"), v, w, n),
                        None => println!("- {p}.{k}"),
                    }
                }
                for (k, _) in y.iter() {
                    if get(a, k).is_none() {
                        println!("+ {p}.{k}")
                    }
                }
            }
            (Value::Array(x), Value::Array(y)) => {
                println!(
                    "{p}: [{}] -> [{}]  {} => {}",
                    x.len(),
                    y.len(),
                    short(&x[0.min(x.len() - 1)..1.min(x.len())].first().cloned().unwrap_or(Value::Null)),
                    short(y.first().unwrap_or(&Value::Null))
                );
                *n += 1;
            }
            _ => {
                println!("{p}: {} -> {}", short(a), short(b));
                *n += 1
            }
        }
    }
    let (ra, rb) = (Resource::parse(&a).unwrap(), Resource::parse(&b).unwrap());
    for k in [FourCC::PHYS, FourCC::CTRL, FourCC::RED2] {
        println!("== {k}");
        for (n, r) in [("a", &ra), ("b", &rb)] {
            let d = r.find(k).unwrap().1;
            println!("{n} head {:02x?}", &d[..120]);
        }
        let (x, y) = (s2_kv3::decode(ra.find(k).unwrap().1).unwrap().to_value(), s2_kv3::decode(rb.find(k).unwrap().1).unwrap().to_value());
        walk("", &x, &y, &mut 0);
    }
    println!("== DATA");
    for (n, r) in [("a", &ra), ("b", &rb)] {
        let d = r.data().unwrap();
        println!("{n} head {:02x?}", &d[..120]);
    }
    walk("", &s2_kv3::decode(ra.data().unwrap()).unwrap().to_value(), &s2_kv3::decode(rb.data().unwrap()).unwrap().to_value(), &mut 0);
    let names = |v: &[u8]| list(&fe_value(v).unwrap(), "m_CtrlName").iter().map(|x| text(x).to_string()).collect::<Vec<_>>();
    let (x, y) = (names(&a), names(&b));
    println!("new nodes: {:?}", y.iter().filter(|n| !x.contains(n)).collect::<Vec<_>>());
    println!("gone nodes: {:?}", x.iter().filter(|n| !y.contains(n)).collect::<Vec<_>>());
}

/// DF_STEPS=<vmdl_c>, DF_OUT=<dir>: the model written back by each step on its own, for Valve's reader.
#[test]
fn write_steps() {
    let Ok(p) = std::env::var("DF_STEPS") else { return };
    let out = std::env::var("DF_OUT").unwrap();
    let b = std::fs::read(p).unwrap();
    let res = Resource::parse(&b).unwrap();
    let phys = res.find(FourCC::PHYS).map(|(_, b)| b).unwrap();
    let idx = res.find(FourCC::PHYS).unwrap().0;
    let doc = s2_kv3::decode(phys).unwrap();
    let same = doc.encode().unwrap();
    let ints = |d: &[u8]| (7..30).map(|i| u32::from_le_bytes(d[i * 4..i * 4 + 4].try_into().unwrap())).collect::<Vec<_>>();
    println!("valve {:?}\nours  {:?}", ints(phys), ints(&same));
    std::fs::write(format!("{out}/h_same.vmdl_c"), rebuild(&res, vec![(FourCC::PHYS, same)]).unwrap()).unwrap();
    let like = Document::from_value_like(&doc.to_value(), &doc).unwrap().encode().unwrap();
    println!("like  {:?}", ints(&like));
    std::fs::write(format!("{out}/h_like.vmdl_c"), rebuild(&res, vec![(FourCC::PHYS, like)]).unwrap()).unwrap();
    let c: AddChain = chain(&["hair_b_0", "hair_b_1", "hair_b_2", "hair_b_3"]);
    for (n, body) in [("chain", vec![]), ("body", vec!["leg_upper_L".to_string()])] {
        let r = add(&b, std::slice::from_ref(&c), &body, std::slice::from_ref(&b), Output::Kept).unwrap();
        let rr = Resource::parse(&r).unwrap();
        println!("{n} {:?}", ints(rr.find(FourCC::PHYS).map(|(_, b)| b).unwrap()));
        std::fs::write(format!("{out}/h_{n}.vmdl_c"), &r).unwrap();
    }
    let (pt, sk) = crate::physics::patch(phys, &[(Path::root().key("m_pFeModel").key("m_NodeIntegrator").index(40).key("flGravity"), 300.0)]).unwrap();
    println!("patch skipped {sk} {:?}", ints(&pt));
    std::fs::write(format!("{out}/h_patch.vmdl_c"), {
        let mut buf = res.to_buf();
        buf.replace(idx, pt).unwrap();
        buf.encode()
    })
    .unwrap();
}

/// DF_BAD=<good vmdl_c;bad vmdl_c>: which lists of the bad one are stored in another form.
#[test]
fn list_forms() {
    let Ok(x) = std::env::var("DF_BAD") else { return };
    let (g, p) = x.split_once(';').unwrap();
    let out = std::env::var("DF_OUT").unwrap();
    let ints = |d: &[u8]| (5..30).map(|i| u32::from_le_bytes(d[i * 4..i * 4 + 4].try_into().unwrap())).collect::<Vec<_>>();
    let load = |p: &str| {
        let b = std::fs::read(p).unwrap();
        let r = Resource::parse(&b).unwrap();
        let keep = s2_kv3::DecodeOptions { keep_empty_typed: true, ..Default::default() };
        s2_kv3::decode_with(r.find(FourCC::PHYS).map(|(_, b)| b).unwrap(), keep).unwrap()
    };
    let (a, b) = (load(g), load(p));
    let raw = std::fs::read(p).unwrap();
    let res = Resource::parse(&raw).unwrap();
    let again = encode(&b.to_value(), &b, Output::Kept).unwrap();
    println!("file  {:?}\nagain {:?}", ints(res.find(FourCC::PHYS).map(|(_, b)| b).unwrap()), ints(&again));
    std::fs::write(format!("{out}/h_again.vmdl_c"), rebuild(&res, vec![(FourCC::PHYS, again)]).unwrap()).unwrap();
    fn form(n: &Node) -> String {
        match &n.value {
            Val::Typed(t) => format!("tag {} sub {} len {}", n.ty.code(), t.elem.code(), t.items.len()),
            Val::Array(i) => format!("tag {} len {}", n.ty.code(), i.len()),
            _ => format!("tag {}", n.ty.code()),
        }
    }
    let Val::Object(fa) = &member(&a.root, "m_pFeModel").unwrap().value else { panic!() };
    let Val::Object(fb) = &member(&b.root, "m_pFeModel").unwrap().value else { panic!() };
    for (k, n) in fb.iter() {
        let o = fa.iter().find(|x| x.0 == *k).map(|x| form(&x.1)).unwrap_or_default();
        if o != form(n) {
            println!("{k}: {o} -> {}", form(n));
        }
    }
}

/// DF_FIX="in_dir.vpk;out_dir.vpk": the same pak with its models' physics repaired.
#[test]
fn fix_pak() {
    let Ok(x) = std::env::var("DF_FIX") else { return };
    let (i, o) = x.split_once(';').unwrap();
    let v = s2_vpk::VpkArchive::open(i).unwrap();
    let files: Vec<(String, Vec<u8>)> = v
        .entries()
        .iter()
        .map(|e| {
            let b = v.read_verified(e).unwrap();
            let h = if e.path().ends_with(".vmdl_c") { heal(&b) } else { None };
            println!("{} {}", e.path(), if h.is_some() { "REPAIRED" } else { "same" });
            (e.path().to_owned(), h.unwrap_or(b))
        })
        .collect();
    s2_vpk::write_vpk(o, &files).unwrap();
    let c = s2_vpk::VpkArchive::open(o).unwrap();
    for e in c.entries() {
        c.read_verified(e).unwrap();
    }
    assert_eq!(c.entries().len(), v.entries().len());
}

/// DF_DUMP_FE=<vmdl_c>: every bone's physics.
#[test]
fn dump_fe() {
    let Ok(p) = std::env::var("DF_DUMP_FE") else { return };
    let b = std::fs::read(p).unwrap();
    let fe = fe_typed(&b).unwrap();
    for i in 0..fe.len() {
        let (name, pinned, im, force, vtx, grav, damp, r, f, m, pos) = node_row(&fe, i);
        if name.starts_with('$') {
            continue;
        }
        let links: Vec<String> = fe
            .rods
            .iter()
            .filter(|r| r.node.contains(&(i as u16)))
            .map(|r| {
                let o = usize::from(if usize::from(r.node[0]) == i { r.node[1] } else { r.node[0] });
                format!("{}({:.2},{:.1}-{:.1})", fe.ctrl_name[o], r.relaxation_factor, r.min_dist, r.max_dist)
            })
            .collect();
        println!(
            "{i} {name}{} im{im:.4} s{:.2} v{vtx:.3} g{:.2} d{damp:.2} r{r:.1} f{f:.2} m{m:x} ({:.0},{:.0},{:.0}) | {}",
            if pinned { "*" } else { "" },
            force.cbrt(),
            grav / 360.0,
            pos[0],
            pos[1],
            pos[2],
            if links.len() > 8 { format!("{} rods", links.len()) } else { links.join(" ") }
        );
    }
    let v = fe_value(&b).unwrap();
    for k in RIGIDS {
        for c in list(&v, k) {
            println!("{k} {} {:?}", text(&list(&v, "m_CtrlName")[num(c, "nNode")]), c);
        }
    }
    let r = Resource::parse(&b).unwrap();
    let phys = s2_kv3::decode(r.find(FourCC::PHYS).map(|(_, b)| b).unwrap()).unwrap().to_value();
    for (k, s) in body_shapes(&phys) {
        println!("BODY {k} {s:?} at {:?}", pose(&Skel::read(&parse(&b).unwrap()).unwrap(), &k).map(|p| p.0));
    }
    if let Value::Object(m) = &v {
        for (k, x) in m {
            if let Value::Array(a) = x {
                if !a.is_empty() {
                    print!("{k}:{} ", a.len())
                }
            } else {
                print!("{k}={x:?} ")
            }
        }
        println!();
    }
}

/// DF_VERTS="in.vmdl_c;out.csv": the drawn mesh's points with their two strongest bones.
#[test]
fn dump_verts() {
    let Ok(x) = std::env::var("DF_VERTS") else { return };
    let (i, o) = x.split_once(';').unwrap();
    let bytes = std::fs::read(i).unwrap();
    let m = parse(&bytes).unwrap();
    let sk = Skel::read(&m).unwrap();
    let mut out = String::new();
    for (bi, vb) in body_vertices(&m).unwrap().iter().enumerate() {
        for (v, p) in vb.positions.iter().enumerate() {
            let name = |b: Option<usize>| b.and_then(|b| sk.names.get(b)).map_or("?", String::as_str);
            let mut b: Vec<(f32, &str)> = (0..vb.influences).filter_map(|k| vb.influence(v, k)).map(|(b, w)| (w, name(b))).collect();
            b.resize(2, (0.0, "?"));
            b.sort_by(|a, b| b.0.total_cmp(&a.0));
            out += &format!("{bi},{},{},{},{},{:.2},{},{:.2}\n", p[0], p[1], p[2], b[0].1, b[0].0, b[1].1, b[1].0);
        }
    }
    std::fs::write(o, out).unwrap();
}

/// DF_RAW="model;name part": every entry of the physics that names a matching node.
#[test]
fn raw_nodes() {
    let Ok(x) = std::env::var("DF_RAW") else { return };
    let (p, part) = x.split_once(';').unwrap();
    let b = std::fs::read(p).unwrap();
    let fe = fe_value(&b).unwrap();
    let names: Vec<String> = list(&fe, "m_CtrlName").iter().map(|n| text(n).to_string()).collect();
    let sk = parse(&b).unwrap().skeleton().unwrap();
    for b in sk.iter().filter(|b| b.name.contains(part)) {
        println!("BONE {} <- {:?} flags {:x}", b.name, usize::try_from(b.parent).ok().map(|p| &sk[p].name), b.flags);
    }
    for (i, n) in names.iter().enumerate().filter(|x| x.1.contains(part)) {
        println!("NODE {i} {n} parent {:?}", list(&fe, "m_SkelParents")[i]);
    }
    for k in NODE_LISTS.iter().filter(|k| **k != "m_Rods" && !k.contains("Simd")) {
        for e in list(&fe, k) {
            let mut hit = vec![];
            if let Value::Object(m) = e {
                for (q, v) in m {
                    if NODE_KEYS.contains(&q.as_str()) {
                        let ix: Vec<i64> = match v {
                            Value::Array(a) => a.iter().filter_map(int).collect(),
                            v => int(v).into_iter().collect(),
                        };
                        for i in ix {
                            if let Some(n) = names.get(i as usize) {
                                hit.push(format!("{q}={n}"));
                            }
                        }
                    }
                }
            }
            if hit.iter().any(|h| h.contains(part)) {
                println!("{k} {hit:?} {}", format!("{e:?}").chars().take(260).collect::<String>());
            }
        }
    }
}

#[test]
fn stray_form() {
    let Ok(p) = std::env::var("DF_STRAY") else { return };
    let fe = fe_value(&std::fs::read(p).unwrap()).unwrap();
    for k in ["m_SimdAnimStrayRadii", "m_Ropes", "m_LockToParent", "m_VertexMaps"] {
        println!("{k}: {:.900}", format!("{:?}", list(&fe, k)));
    }
    let m = list(&fe, "m_TreeCollisionMasks");
    println!(
        "masks {:?}",
        m.iter().map(|x| int(x).unwrap()).fold(BTreeMap::new(), |mut a, x| {
            *a.entry(x).or_insert(0) += 1;
            a
        })
    );
    println!("root {:?} par {:?}", m.last(), list(&fe, "m_TreeParents").last());
}

/// DF_MAKE="in.vmdl_c;out.vmdl_c;settings json": a model with those settings, as the app would.
#[test]
fn make_model() {
    let Ok(x) = std::env::var("DF_MAKE") else { return };
    let p: Vec<&str> = x.splitn(3, ';').collect();
    let s: crate::physics::PhysSettings = serde_json::from_str(p[2]).unwrap();
    let v = s2_vpk::VpkArchive::open(GAME).unwrap();
    let b = crate::physics::build(std::fs::read(p[0]).unwrap(), &s, &donors(&v), Output::Kept).unwrap();
    std::fs::write(p[1], b).unwrap();
}

/// DF_GAME=1: loosening every hero's hair and skirts reads back (DF_DUMP: written out too).
#[test]
fn loosen_heroes() {
    if std::env::var("DF_GAME").is_err() {
        return;
    }
    let v = s2_vpk::VpkArchive::open(GAME).unwrap();
    let don = donors(&v);
    let (mut ok, mut same, mut bad) = (0, 0, 0);
    for e in v.entries().iter().filter(|e| e.path().starts_with("models/heroes") && e.path().ends_with(".vmdl_c")) {
        let Ok(b) = v.read(e) else { continue };
        if fe_value(&b).is_none() {
            continue;
        }
        match loosen(&b, 0.5, &HashSet::new(), &don, Output::Kept) {
            Ok(o) if o == b => same += 1,
            Ok(o) => {
                ok += 1;
                let r = Resource::parse(&o).unwrap();
                assert!(!s2_kv3::decode(r.find(FourCC::PHYS).map(|(_, b)| b).unwrap()).unwrap().has_empty_typed());
                if let Ok(d) = std::env::var("DF_DUMP") {
                    if ok % 2 == 0 {
                        std::fs::write(format!("{d}/l_{ok}.vmdl_c"), &o).unwrap();
                    }
                }
            }
            Err(x) => {
                bad += 1;
                println!("{}: {x}", e.path())
            }
        }
    }
    println!("loosened {ok}, nothing to loosen {same}, refused {bad}");
}

/// DF_PACK="in pak;out pak;settings json": the pak with its hero model built with those settings.
#[test]
fn pack_model() {
    let Ok(x) = std::env::var("DF_PACK") else { return };
    let p: Vec<&str> = x.splitn(3, ';').collect();
    let s: crate::physics::PhysSettings = serde_json::from_str(p[2]).unwrap();
    let game = s2_vpk::VpkArchive::open(GAME).unwrap();
    let v = s2_vpk::VpkArchive::open(p[0]).unwrap();
    let files: Vec<(String, Vec<u8>)> = v
        .entries()
        .iter()
        .map(|e| {
            let b = v.read_verified(e).unwrap();
            (e.path().to_owned(), if e.path().ends_with(".vmdl_c") { crate::physics::build(b, &s, &donors(&game), Output::Kept).unwrap() } else { b })
        })
        .collect();
    s2_vpk::write_vpk(p[1], &files).unwrap();
    let c = s2_vpk::VpkArchive::open(p[1]).unwrap();
    for e in c.entries() {
        c.read_verified(e).unwrap();
    }
    assert_eq!(c.entries().len(), v.entries().len());
}

/// DF_KINDS=1: per kind of part, the middle values of Valve's own chains (for the presets).
#[test]
fn survey_kinds() {
    if std::env::var("DF_KINDS").is_err() {
        return;
    }
    let v = s2_vpk::VpkArchive::open(GAME).unwrap();
    let kinds: &[(&str, &[&str])] = &[
        ("bangs", &["bang", "fringe"]),
        ("pony", &["pony", "pigtail", "braid"]),
        ("hair", &["hair"]),
        ("skirt", &["skirt", "dress"]),
        ("cape", &["cape", "cloak"]),
        ("coat", &["coat", "jacket", "robe", "lapel"]),
        ("scarf", &["scarf", "tie", "ribbon", "bow_", "sash", "veil"]),
        ("sleeve", &["sleeve", "cuff"]),
        ("cloth", &["cloth", "flap", "apron", "hood"]),
        ("strap", &["strap", "belt", "pouch", "bag", "purse", "holster"]),
        ("chain", &["chain", "rope", "cord", "cable", "charm", "pendant", "necklace", "earring", "tassel"]),
        ("tail", &["tail"]),
        ("ear", &["ear_", "ears", "_ear"]),
        ("wing", &["wing", "feather"]),
        ("beard", &["beard", "mustache"]),
        ("tentacle", &["tentacle", "tongue", "antenna"]),
        ("body", &["breast", "boob", "butt", "belly", "chest_fat", "jiggle", "fat"]),
    ];
    let mut rows: BTreeMap<&str, Vec<(String, [f64; 9])>> = BTreeMap::new();
    let mut seen = HashSet::new();
    let mut jig = 0;
    for e in v.entries() {
        if !e.path().starts_with("models/") || !e.path().ends_with(".vmdl_c") {
            continue;
        }
        let Ok(b) = v.read(e) else { continue };
        let Some(fe) = fe_typed(&b) else { continue };
        let stem = e.path().rsplit('/').next().unwrap().to_string();
        if !seen.insert(stem.clone()) {
            continue;
        }
        for j in list(&fe_value(&b).unwrap(), "m_JiggleBones") {
            jig += 1;
            let n = num(j, "m_nNode");
            println!("JIG {stem} {} {:?}", fe.ctrl_name[n], get(j, "m_jiggleBone"));
        }
        let name = |i: usize| fe.ctrl_name[i].to_lowercase();
        let pinned = |i: usize| node_row(&fe, i).1;
        let kind = |i: usize| if name(i).starts_with('$') { None } else { kinds.iter().find(|(_, l)| l.iter().any(|x| name(i).contains(x))).map(|k| k.0) };
        let dy: Vec<usize> = (0..fe.len()).filter(|&i| !pinned(i)).collect();
        let parent = |i: usize| i32::from(fe.skel_parents.get(i).copied().unwrap_or(-1));
        // Chains: from each tip up to the first fixed bone.
        for &tip in dy.iter().filter(|&&i| !dy.iter().any(|&j| parent(j) == i as i32)) {
            let Some(k) = kind(tip) else { continue };
            let mut c = vec![tip];
            while parent(c[c.len() - 1]) >= 0 && !pinned(parent(c[c.len() - 1]) as usize) && c.len() < 60 {
                c.push(parent(c[c.len() - 1]) as usize);
            }
            let (t, p) = (node_row(&fe, *c.last().unwrap()), node_row(&fe, tip));
            let inside = |r: &s2_model::FeRod| r.node.iter().all(|&n| c.contains(&usize::from(n)));
            let bend: Vec<f64> = fe.rods.iter().filter(|r| inside(r) && r.relaxation_factor < 0.999).map(|r| f64::from(r.relaxation_factor)).collect();
            rows.entry(k).or_default().push((
                format!("{stem}:{}", p.0),
                [
                    c.len() as f64,
                    f64::from(t.3).cbrt(),
                    f64::from(p.3).cbrt(),
                    f64::from(t.4),
                    f64::from(p.5) / 360.0,
                    f64::from(t.7),
                    f64::from(p.7),
                    f64::from(p.8),
                    if bend.is_empty() { -1.0 } else { bend.iter().sum::<f64>() / bend.len() as f64 },
                ],
            ));
        }
    }
    println!("jiggle bones in the game: {jig}");
    for (k, r) in &rows {
        let col = |i: usize, q: f64| {
            let mut x: Vec<f64> = r.iter().map(|y| y.1[i]).collect();
            x.sort_by(f64::total_cmp);
            x[((x.len() - 1) as f64 * q) as usize]
        };
        println!("KIND {k} n={} (len, top, tip, vtx, grav, r0, r1, fric, bend)", r.len());
        for q in [0.25, 0.5, 0.75] {
            println!("   q{q}: {}", (0..9).map(|i| format!("{:.2}", col(i, q))).collect::<Vec<_>>().join(" "));
        }
        let mut m: Vec<&str> = r.iter().map(|x| x.0.split(':').next().unwrap()).collect();
        m.dedup();
        println!("   {}", m.iter().take(14).copied().collect::<Vec<_>>().join(" "));
    }
}

/// A jiggle bone with every option on, as Valve's compiler writes it (flags 113).
#[test]
fn jiggle_options() {
    if std::env::var("DF_GAME").is_err() {
        return;
    }
    let v = s2_vpk::VpkArchive::open(GAME).unwrap();
    let b = v.read(v.get("models/heroes_staging/haze/haze.vmdl_c").unwrap()).unwrap();
    let o = offer(&b).unwrap();
    let bone = o.bones.iter().find(|x| x.cloth.is_none() && !x.body).unwrap().name.clone();
    let c: AddChain = serde_json::from_value(serde_json::json!({ "bones": [bone], "spring": 60, "damping": 4, "spring2": 66, "damping2": 5, "sag": 40, "bounce": 77, "bounce_damping": 6, "bounce_max": 2 })).unwrap();
    let out = add(&b, &[c], &[], &donors(&v), Output::Kept).unwrap();
    let fe = fe_value(&out).unwrap();
    let j = &list(&fe, "m_JiggleBones")[0];
    let j = get(j, "m_jiggleBone").unwrap();
    for (k, want) in [
        ("m_nFlags", 113.0),
        ("m_flTipMass", 40.0),
        ("m_flYawStiffness", 60.0),
        ("m_flPitchStiffness", 66.0),
        ("m_flPitchDamping", 5.0),
        ("m_flBaseStiffness", 77.0),
        ("m_flBaseDamping", 6.0),
        ("m_flBaseMinLeft", -2.0),
        ("m_flBaseMaxUp", 2.0),
    ] {
        assert!((float(get(j, k).unwrap()) - want).abs() < 1e-4, "{k}");
    }
    let (_, e) = extras(&out);
    assert_eq!(e[0].base_limits, [[-2.0, 2.0]; 3]);
    assert!(e[0].swing_limits.is_none());
    if let Ok(d) = std::env::var("DF_DUMP") {
        std::fs::write(format!("{d}/v_jigopts.vmdl_c"), &out).unwrap();
    }
}

/// DF_BLENDER_JIGGLE: a model compiled from core.physics.jiggle_params.
#[test]
fn blender_jiggle_limits() {
    let Ok(path) = std::env::var("DF_BLENDER_JIGGLE") else { return };
    let (_, jiggles) = extras(&std::fs::read(path).unwrap());
    assert!(!jiggles.is_empty());
    for j in jiggles {
        assert_eq!(j.bounce, 0.0);
        assert!((j.angle.to_degrees() - 25.0).abs() < 1e-4);
        for [lo, hi] in j.swing_limits.unwrap() {
            assert!((lo.to_degrees() + 20.0).abs() < 1e-4);
            assert!((hi.to_degrees() - 20.0).abs() < 1e-4);
        }
    }
}

/// DF_GAME=1: a preview build holds the same physics as the saved one, only uncompressed; the skeleton keeps its compression.
#[test]
fn preview_is_the_saved_physics_uncompressed() {
    if std::env::var("DF_GAME").is_err() {
        return;
    }
    let v = s2_vpk::VpkArchive::open(GAME).unwrap();
    let b = v.read(v.get("models/heroes_staging/haze/haze.vmdl_c").unwrap()).unwrap();
    let bones = offer(&b).unwrap().bones;
    let tip = bones
        .iter()
        .find(|x| x.parent >= 0 && !x.body && x.cloth.is_none() && !bones[x.parent as usize].body && bones[x.parent as usize].cloth.is_none())
        .unwrap();
    let c = chain(&[&bones[tip.parent as usize].name, &tip.name]);
    let (kept, fast) = (add(&b, std::slice::from_ref(&c), &[], &donors(&v), Output::Kept).unwrap(), add(&b, &[c], &[], &donors(&v), Output::Preview).unwrap());
    let (game, k, f) = (Resource::parse(&b).unwrap(), Resource::parse(&kept).unwrap(), Resource::parse(&fast).unwrap());
    for kind in [FourCC::PHYS, FourCC::DATA] {
        let doc = |r: &Resource| s2_kv3::decode(r.find(kind).unwrap().1).unwrap();
        let (g, k, f) = (doc(&game), doc(&k), doc(&f));
        assert_eq!(k.root, f.root, "{kind}");
        let fast = if kind == FourCC::PHYS { Compression::None } else { g.header.compression };
        assert_eq!((k.header.compression, f.header.compression), (g.header.compression, fast), "{kind}");
    }
}

#[test]
fn heal_turns_empty_typed_lists_into_plain_ones() {
    // m_Rods as a typed list: with one item, and with none, as older versions of this app wrote it.
    let block = |n: usize| {
        let rods = Node::new(WireType::ArrayTypedAux, Val::Typed(s2_kv3::Typed { elem: WireType::True, flag: None, items: vec![Val::None; n] }));
        let fe = Node::new(WireType::Object, Val::Object(vec![("m_Rods".into(), rods)]));
        let header = s2_kv3::Header { version: s2_kv3::Version::V5, format: s2_kv3::Guid::GENERIC, compression: Compression::None, dict_id: 0 };
        Document::new(header, Node::new(WireType::Object, Val::Object(vec![("m_pFeModel".into(), fe)]))).encode().unwrap()
    };
    let (one, two) = (block(1), block(2));
    let count = (0..one.len()).find(|&i| one[i] != two[i]).unwrap();
    let mut empty = one.clone();
    empty[count] = 0;
    let model = |phys: Vec<u8>| rebuild(&Resource::parse(&small_model(1)).unwrap(), vec![(FourCC::PHYS, phys)]).unwrap();
    assert_eq!(heal(&model(one)), None);
    let healed = heal(&model(empty.clone())).unwrap();
    let d = s2_kv3::decode(Resource::parse(&healed).unwrap().find(FourCC::PHYS).unwrap().1).unwrap();
    assert_eq!(d.get(&Path::root().key("m_pFeModel").key("m_Rods")).map(|n| (n.ty, n.len())), Some((WireType::Array, 0)));
    // A model s2-model refuses (no DATA block) is still healed, as before.
    let mut bare = s2_resource::ResourceBuf::new(0);
    bare.push(FourCC::PHYS, empty).unwrap();
    let bare = bare.encode();
    assert!(s2_model::Model::parse_with(&bare, Limits::default().with_lenient(true)).is_err());
    let healed = heal(&bare).unwrap();
    let d = s2_kv3::decode(Resource::parse(&healed).unwrap().find(FourCC::PHYS).unwrap().1).unwrap();
    assert_eq!(d.get(&Path::root().key("m_pFeModel").key("m_Rods")).map(|n| (n.ty, n.len())), Some((WireType::Array, 0)));
}

/// A model with a skirt node whose physics holds a typed list with `items` entries; none is how older builds of this app wrote it.
fn small_model_with(items: usize, with_ctrl: bool) -> Vec<u8> {
    let text = |s: &str| Value::String(s.into());
    let pose = |z: f64| fs(&[0.0, 0.0, z, 1.0, 0.0, 0.0, 0.0, 1.0]);
    let integrator =
        |g: f64| obj(vec![("flPointDamping", f(0.0)), ("flAnimationForceAttraction", f(0.5)), ("flAnimationVertexAttraction", f(0.5)), ("flGravity", f(g))]);
    let fe = obj(vec![
        ("m_nNodeCount", u(2)),
        ("m_nStaticNodes", u(1)),
        ("m_nRotLockStaticNodes", u(0)),
        ("m_nFirstPositionDrivenNode", u(2)),
        ("m_CtrlName", Value::Array(vec![text("pelvis"), text("skirt_1")])),
        ("m_CtrlHash", Value::Array(vec![u(0), u(1)])),
        ("m_InitPose", Value::Array(vec![pose(0.0), pose(-10.0)])),
        ("m_SkelParents", Value::Array(vec![Value::Int(-1), Value::Int(0)])),
        ("m_NodeInvMasses", fs(&[0.0, 1.0])),
        ("m_NodeIntegrator", Value::Array(vec![integrator(0.0), integrator(360.0)])),
        ("m_NodeCollisionRadii", fs(&[1.0])),
        ("m_DynNodeFriction", fs(&[0.5])),
        ("m_DynNodeWindBases", Value::Array(vec![obj(vec![("nNodeX0", u(0)), ("nNodeX1", u(0)), ("nNodeY0", u(0)), ("nNodeY1", u(0))])])),
        ("m_AnimStrayRadii", Value::Array(vec![obj(vec![("nNode", us(&[1, 1])), ("flMaxDist", f(5.0)), ("flRelaxationFactor", f(1.0))])])),
        // The settings and the one-leaf collision tree every game file has.
        ("m_nStaticNodeFlags", u(0)),
        ("m_nDynamicNodeFlags", u(0)),
        ("m_nExtraIterations", u(0)),
        ("m_nExtraGoalIterations", u(0)),
        ("m_flDefaultGravityScale", f(1.0)),
        ("m_flAddWorldCollisionRadius", f(0.0)),
        ("m_TreeParents", us(&[0])),
        ("m_TreeCollisionMasks", us(&[15])),
        ("m_TreeChildren", Value::Array(vec![])),
    ]);
    let mut phys = Node::from_value(&obj(vec![("m_pFeModel", fe)]), s2_kv3::Version::V5).unwrap();
    let free = Node::new(WireType::ArrayTypedAux, Val::Typed(s2_kv3::Typed { elem: WireType::Int64One, flag: None, items: vec![Val::None; items] }));
    match &mut node_mut(&mut phys, "m_pFeModel").unwrap().value {
        Val::Object(m) => m.push(("m_FreeNodes".into(), free)),
        _ => unreachable!(),
    }
    let header = s2_kv3::Header { version: s2_kv3::Version::V5, format: s2_kv3::Guid::GENERIC, compression: Compression::None, dict_id: 0 };
    let phys = Document::new(header.clone(), phys).encode().unwrap();
    let skeleton = obj(vec![
        ("m_boneName", Value::Array(vec![text("pelvis"), text("skirt_1")])),
        ("m_nParent", Value::Array(vec![Value::Int(-1), Value::Int(0)])),
        ("m_nFlag", Value::Array(vec![u(0), u(0)])),
        ("m_bonePosParent", Value::Array(vec![fs(&[0.0, 0.0, 0.0]), fs(&[0.0, 0.0, -10.0])])),
        ("m_boneRotParent", Value::Array(vec![fs(&[0.0, 0.0, 0.0, 1.0]), fs(&[0.0, 0.0, 0.0, 1.0])])),
        ("m_boneScaleParent", fs(&[1.0, 1.0])),
        ("m_boneSphere", fs(&[0.0, 0.0])),
    ]);
    let data = Document::new(header, Node::from_value(&obj(vec![("m_modelSkeleton", skeleton)]), s2_kv3::Version::V5).unwrap()).encode().unwrap();
    let mut buf = s2_resource::ResourceBuf::new(0);
    buf.push(FourCC::DATA, data).unwrap();
    buf.push(FourCC::PHYS, phys).unwrap();
    if with_ctrl {
        let ctrl = obj(vec![("embedded_physics", obj(vec![("phys_data_block", u(1))]))]);
        buf.push(FourCC::CTRL, Document::new(header, Node::from_value(&ctrl, s2_kv3::Version::V5).unwrap()).encode().unwrap()).unwrap();
    }
    buf.encode()
}

fn small_model(items: usize) -> Vec<u8> {
    small_model_with(items, true)
}

/// `small_model` without physics: DATA and a block map that names none.
fn bare_model() -> Vec<u8> {
    let small = small_model(1);
    let res = Resource::parse(&small).unwrap();
    let header = s2_kv3::Header { version: s2_kv3::Version::V5, format: s2_kv3::Guid::GENERIC, compression: Compression::None, dict_id: 0 };
    let ctrl = Document::new(header, Node::from_value(&obj(vec![("embedded_meshes", Value::Array(vec![]))]), s2_kv3::Version::V5).unwrap());
    let mut buf = s2_resource::ResourceBuf::new(0);
    buf.push(FourCC::DATA, res.data().unwrap().to_vec()).unwrap();
    buf.push(FourCC::CTRL, ctrl.encode().unwrap()).unwrap();
    buf.encode()
}

#[test]
fn new_physics_goes_just_before_the_block_map() {
    let out = add(&bare_model(), &[chain(&["pelvis", "skirt_1"])], &[], &[small_model(1)], Output::Kept).unwrap();
    let res = Resource::parse(&out).unwrap();
    assert_eq!(res.blocks().iter().map(|b| b.kind).collect::<Vec<_>>(), [FourCC::DATA, FourCC::PHYS, FourCC::CTRL]);
    let ctrl = s2_kv3::decode(res.find(FourCC::CTRL).unwrap().1).unwrap();
    assert_eq!(ctrl.get(&Path::root().key("embedded_physics").key("phys_data_block")).and_then(|n| n.as_f64()), Some(1.0));
    let flags = s2_model::Model::parse(&out).unwrap().skeleton().unwrap().iter().map(|b| b.flags).collect::<Vec<_>>();
    assert!(flags.iter().all(|f| f & 8 != 0), "{flags:?}");
}

#[test]
fn hidden_bones_say_why() {
    let sk = |names: &[&str]| -> Vec<String> { names.iter().map(|n| n.to_string()).collect() };
    let names = sk(&["pelvis", "skirt_1"]);
    let bone = |i: usize| offer(&small_model(1)).unwrap().bones.swap_remove(i);
    assert_eq!((bone(0).name, bone(0).hidden), (names[0].clone(), Some("already holds physics in place")));
    assert_eq!((bone(1).name, bone(1).hidden), (names[1].clone(), Some("already has physics")));
    // The first reason that applies: the body, then physics, then the mesh.
    assert_eq!(why_hidden(true, Some("moving"), false), Some("carries the body, a weapon or the camera"));
    assert_eq!(why_hidden(false, None, false), Some("moves no part of the mesh"));
    assert_eq!(why_hidden(false, None, true), None);
}

#[test]
fn hip_balls_need_the_pelvis_rest_pose() {
    let mut fe = fe_value(&small_model(1)).unwrap();
    *slot(&mut fe, "m_InitPose").unwrap() = Value::Array(vec![]);
    let before = fe.clone();
    add_hips(&mut fe, &[], &["pelvis".into()]).unwrap();
    assert_eq!(fe, before);
}

#[test]
fn tune_refuses_physics_the_control_block_does_not_name() {
    let settings: crate::physics::PhysSettings = serde_json::from_value(serde_json::json!({ "groups": { "b:skirt": { "stiffness": 0.5 } } })).unwrap();
    assert!(crate::physics::tune(small_model_with(1, true), &settings, &[]).unwrap().is_some());
    assert!(crate::physics::tune(small_model_with(1, false), &settings, &[]).is_err());
}

/// A ragdoll-only physics block (no cloth model) that the block map names.
fn ragdoll_only_model() -> Vec<u8> {
    let header = s2_kv3::Header { version: s2_kv3::Version::V5, format: s2_kv3::Guid::GENERIC, compression: Compression::None, dict_id: 0 };
    let phys = Document::new(header, Node::from_value(&obj(vec![("m_parts", Value::Array(vec![]))]), s2_kv3::Version::V5).unwrap()).encode().unwrap();
    rebuild(&Resource::parse(&small_model(1)).unwrap(), vec![(FourCC::PHYS, phys)]).unwrap()
}

#[test]
fn default_settings_drop_the_edit_on_physics_without_a_cloth_model() {
    let none = crate::physics::PhysSettings::default();
    assert!(crate::physics::tune(ragdoll_only_model(), &none, &[]).unwrap().is_none());
    assert!(crate::physics::tune(small_model_with(1, false), &none, &[]).is_err());
}

/// DF_GAME=1: on heroes whose physics has no cloth model, add a chain, then save defaults: the edit goes.
#[test]
fn ragdoll_only_heroes_save_a_chain_then_defaults() {
    if std::env::var("DF_GAME").is_err() {
        return;
    }
    let v = s2_vpk::VpkArchive::open(GAME).unwrap();
    let don = donors(&v);
    for path in ["models/heroes_staging/digger/digger.vmdl_c", "models/heroes_staging/wrecker/wrecker.vmdl_c"] {
        let b = v.read(v.get(path).unwrap_or_else(|| panic!("{path}"))).unwrap();
        let m = s2_model::Model::parse(&b).unwrap();
        assert!(m.physics().is_some() && m.fe_model().unwrap().is_none(), "{path}");
        let o = offer(&b).unwrap().bones;
        let free = |i: usize| o[i].cloth.is_none() && !o[i].body;
        let tip = (0..o.len()).find(|&i| free(i) && o[i].parent >= 0 && free(o[i].parent as usize) && o[i].pos != o[o[i].parent as usize].pos).unwrap();
        let bones = [&o[o[tip].parent as usize].name, &o[tip].name];
        let with: crate::physics::PhysSettings = serde_json::from_value(serde_json::json!({ "added": [{ "bones": bones }] })).unwrap();
        assert!(crate::physics::tune(b.clone(), &with, &don).unwrap().is_some(), "{path}");
        let back = crate::physics::tune(b, &crate::physics::PhysSettings::default(), &don);
        assert!(matches!(back, Ok(None)), "{path}: {:?}", back.map(|o| o.is_some()));
    }
}

/// `small_model` with its typed list emptied: the count is the only byte that differs from one with two items.
fn emptied_model() -> Vec<u8> {
    let (one, two) = (small_model(1), small_model(2));
    let phys = |m: &[u8]| Resource::parse(m).unwrap().find(FourCC::PHYS).unwrap().1.to_vec();
    let at = (0..phys(&one).len()).find(|&i| phys(&one)[i] != phys(&two)[i]).unwrap();
    let mut empty = phys(&one);
    empty[at] = 0;
    assert!(s2_kv3::decode(&empty).is_err());
    let res = Resource::parse(&one).unwrap();
    rebuild(&res, vec![(FourCC::PHYS, empty)]).unwrap()
}

fn phys_of(model: &[u8]) -> Result<Document, s2_kv3::Error> {
    s2_kv3::decode(Resource::parse(model).unwrap().find(FourCC::PHYS).unwrap().1)
}

fn node_value(model: &[u8], key: &str) -> f64 {
    let path = Path::root().key("m_pFeModel").key("m_NodeIntegrator").index(1).key(key);
    phys_of(model).unwrap().get(&path).and_then(|n| n.as_f64()).unwrap()
}

#[test]
fn fe_value_and_leashes_read_a_model_with_an_empty_typed_list() {
    let bad = emptied_model();
    assert_eq!(fe_value(&bad).as_ref().map(|fe| list(fe, "m_CtrlName").len()), Some(2));
    assert_eq!(leashes(&bad).len(), 1);
}

#[test]
fn offer_reads_a_model_with_an_empty_typed_list() {
    let cloth = |m: &[u8]| offer(m).unwrap().bones.iter().map(|b| b.cloth).collect::<Vec<_>>();
    assert_eq!(cloth(&small_model(1)), [Some("fixed"), Some("moving")]);
    assert_eq!(cloth(&emptied_model()), [Some("fixed"), Some("moving")]);
}

#[test]
fn loosen_repairs_a_model_with_an_empty_typed_list() {
    let (bad, good) = (emptied_model(), small_model(1));
    let out = loosen(&bad, 0.5, &HashSet::new(), &[good], Output::Kept).unwrap();
    assert!(node_value(&out, "flAnimationForceAttraction") != 0.5);
    assert!(phys_of(&out).is_ok());
}

#[test]
fn add_repairs_a_model_with_an_empty_typed_list() {
    let (bad, good) = (emptied_model(), small_model(1));
    let out = add(&bad, &[], &[], &[good], Output::Kept).unwrap();
    assert!(phys_of(&out).is_ok());
}

#[test]
fn tune_repairs_a_model_with_an_empty_typed_list() {
    let settings: crate::physics::PhysSettings = serde_json::from_value(serde_json::json!({ "groups": { "b:skirt": { "stiffness": 0.5 } } })).unwrap();
    let (out, applied) = crate::physics::tune(emptied_model(), &settings, &[]).unwrap().unwrap();
    // Two integrator numbers and the leash.
    assert_eq!(serde_json::to_value(&applied).unwrap(), serde_json::json!({ "changed": 3, "skipped": 0 }));
    assert_eq!(node_value(&out, "flAnimationVertexAttraction"), 0.25);
    assert!(phys_of(&out).is_ok());
}

/// `small_model` with a second physics block, the one its block map names.
fn two_physics_model() -> Vec<u8> {
    let small = small_model(1);
    let res = Resource::parse(&small).unwrap();
    let header = s2_kv3::Header { version: s2_kv3::Version::V5, format: s2_kv3::Guid::GENERIC, compression: Compression::None, dict_id: 0 };
    let ctrl = obj(vec![("embedded_physics", obj(vec![("phys_data_block", u(2))]))]);
    let phys = res.find(FourCC::PHYS).unwrap().1.to_vec();
    let mut buf = s2_resource::ResourceBuf::new(0);
    buf.push(FourCC::DATA, res.data().unwrap().to_vec()).unwrap();
    buf.push(FourCC::PHYS, phys.clone()).unwrap();
    buf.push(FourCC::PHYS, phys).unwrap();
    buf.push(FourCC::CTRL, Document::new(header, Node::from_value(&ctrl, s2_kv3::Version::V5).unwrap()).encode().unwrap()).unwrap();
    buf.encode()
}

#[test]
fn a_model_with_two_physics_blocks_is_refused() {
    let model = two_physics_model();
    assert!(s2_model::Model::parse(&model).is_ok());
    let settings: crate::physics::PhysSettings = serde_json::from_value(serde_json::json!({ "groups": { "b:skirt": { "stiffness": 0.5 } } })).unwrap();
    let errors = [
        crate::physics::tune(model.clone(), &settings, &[]).map(|_| ()),
        add(&model, &[chain(&["pelvis", "skirt_1"])], &[], &[small_model(1)], Output::Kept).map(|_| ()),
        loosen(&model, 0.5, &HashSet::new(), &[small_model(1)], Output::Kept).map(|_| ()),
    ];
    for e in errors {
        assert!(e.as_ref().is_err_and(|e| e.contains("2 physics blocks")), "{e:?}");
    }
}

#[test]
fn a_bone_flag_that_cannot_be_written_says_which_bone_and_why() {
    let e = flag_error("skirt_1", s2_model::Error::NoBone("skirt_1".into()));
    assert!(e.contains("skirt_1") && e.contains("no bone"), "{e}");
}

/// Haze with a few bytes of its `kind` block changed: the `want`-th of the review's fixed sequence.
pub(crate) fn damaged(game: &[u8], kind: FourCC, want: usize) -> Vec<u8> {
    let res = Resource::parse(game).unwrap();
    let (at, block) = res.find(kind).unwrap();
    let d = s2_kv3::decode(block).unwrap();
    let mut header = d.header;
    header.compression = Compression::None;
    let plain = Document::new(header, d.root.clone()).encode().unwrap();
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for it in 0.. {
        let mut b = plain.clone();
        for _ in 0..(1 + rnd() % 4) {
            let i = (rnd() as usize) % b.len();
            b[i] = rnd() as u8;
        }
        if it == want {
            let mut buf = res.to_buf();
            buf.replace(at, b).unwrap();
            return buf.encode();
        }
    }
    unreachable!()
}

/// DF_GAME=1: a few broken bytes made the older reader ask for over 100 GB and end the app; every physics path now says why it stops.
#[test]
fn damaged_models_give_an_error_on_every_physics_path() {
    if std::env::var("DF_GAME").is_err() {
        return;
    }
    let v = s2_vpk::VpkArchive::open(GAME).unwrap();
    let haze = v.read(v.get("models/heroes_staging/haze/haze.vmdl_c").unwrap()).unwrap();
    let don = donors(&v);
    let settings: crate::physics::PhysSettings = serde_json::from_value(serde_json::json!({ "groups": { "b:hair": { "stiffness": 0.5 } } })).unwrap();
    let pair = || chain(&["weapon_hand_R", "magazine_R"]);
    for b in [damaged(&haze, FourCC::DATA, 17), damaged(&haze, FourCC::PHYS, 21)] {
        let p = "models/heroes_staging/haze/haze.vmdl_c";
        let paths = [
            ("list", crate::physics::phys_dynamic(&b).map(|_| ())),
            ("read", crate::physics::read_info(p, &b, None).map(|_| ())),
            ("offer", offer(&b).map(|_| ())),
            ("tune", crate::physics::tune(b.clone(), &settings, &don).map(|_| ())),
            ("add", add(&b, &[pair()], &[], &don, Output::Kept).map(|_| ())),
            ("loosen", loosen(&b, 0.5, &HashSet::new(), &don, Output::Kept).map(|_| ())),
        ];
        for (what, r) in paths {
            let e = r.err().unwrap_or_else(|| panic!("{what} read a damaged model"));
            assert!(e.contains("does not read"), "{what}: {e}");
        }
    }
}

/// DF_GAME=1: every node name of every game model's physics hashes to the `m_CtrlHash` the game stores, with both hash functions.
#[test]
fn node_names_hash_as_the_game_stores_them() {
    if std::env::var("DF_GAME").is_err() {
        return;
    }
    let v = s2_vpk::VpkArchive::open(GAME).unwrap();
    let (mut names, mut models, mut cased) = (0, 0, 0);
    for e in v.entries().iter().filter(|e| e.path().ends_with(".vmdl_c")) {
        let Some(doc) = v.read(e).ok().and_then(|b| phys_doc(&b)) else { continue };
        let Some(fe) = doc.to_value().get("m_pFeModel").cloned() else { continue };
        models += 1;
        for (n, h) in list(&fe, "m_CtrlName").iter().zip(list(&fe, "m_CtrlHash")) {
            let (n, h) = (text(n), int(h).unwrap() as u64);
            let old = u64::from(morphic::vfx_expr::murmur2(n.to_lowercase().as_bytes(), 0x3141_5926));
            assert_eq!((name_hash(n), old), (h, h), "{} {n}", e.path());
            cased += usize::from(n.chars().any(|c| c.is_ascii_uppercase()));
            names += 1;
        }
    }
    eprintln!("{names} names ({cased} with capitals) in {models} models");
    assert!(names > 10_000);
}

#[test]
fn node_names_hash_with_any_capitals_and_the_name_seed() {
    // Names and hashes from models/abilities/magician_cloneturret_model.vmdl_c.
    for (n, h) in [("leg_upper_L_TWIST", 0x7053_bee0), ("leg_upper_R_TWIST", 0xdb34_3ed7), ("leg_lower_L", 0xabdc_5955)] {
        assert_eq!(name_hash(n), h, "{n}");
        assert_eq!(name_hash(&n.to_uppercase()), h, "{n}");
    }
    assert_eq!(s2_material::expr::NAME_SEED, 0x3141_5926);
}

/// The skeleton and skin as the older reader read them, copied as they were before the swap: the reference the pins compare with.
mod old {
    use super::*;

    pub(super) type OldBone = (String, i32, [f64; 3], [f64; 4]);

    /// Each bone's name, parent, and position and rotation taken from the old bind matrix.
    pub(super) fn bones(bytes: &[u8]) -> Option<Vec<OldBone>> {
        let sk = morphic::model::decode_skeleton(bytes).ok()?;
        let pose = |b: &morphic::model::Bone| {
            let m = &b.global_bind.m;
            let m = |r: usize, c: usize| f64::from(m[r * 4 + c]);
            let mut a = [[0.0; 3]; 3];
            for (r, row) in a.iter_mut().enumerate() {
                let l = (0..3).map(|c| m(r, c) * m(r, c)).sum::<f64>().sqrt().max(1e-9);
                for (c, x) in row.iter_mut().enumerate() {
                    *x = m(r, c) / l;
                }
            }
            let t = a[0][0] + a[1][1] + a[2][2];
            let q = if t > 0.0 {
                let s = (t + 1.0).sqrt() * 2.0;
                [(a[1][2] - a[2][1]) / s, (a[2][0] - a[0][2]) / s, (a[0][1] - a[1][0]) / s, 0.25 * s]
            } else if a[0][0] > a[1][1] && a[0][0] > a[2][2] {
                let s = (1.0 + a[0][0] - a[1][1] - a[2][2]).sqrt() * 2.0;
                [0.25 * s, (a[0][1] + a[1][0]) / s, (a[0][2] + a[2][0]) / s, (a[1][2] - a[2][1]) / s]
            } else if a[1][1] > a[2][2] {
                let s = (1.0 + a[1][1] - a[0][0] - a[2][2]).sqrt() * 2.0;
                [(a[0][1] + a[1][0]) / s, 0.25 * s, (a[1][2] + a[2][1]) / s, (a[2][0] - a[0][2]) / s]
            } else {
                let s = (1.0 + a[2][2] - a[0][0] - a[1][1]).sqrt() * 2.0;
                [(a[0][2] + a[2][0]) / s, (a[1][2] + a[2][1]) / s, 0.25 * s, (a[0][1] - a[1][0]) / s]
            };
            ([m(3, 0), m(3, 1), m(3, 2)], q)
        };
        Some(
            sk.bones
                .iter()
                .map(|b| {
                    let (p, q) = pose(b);
                    (b.name.clone(), b.parent.map_or(-1, |p| p as i32), p, q)
                })
                .collect(),
        )
    }

    /// The body's vertex buffers in the new form: joints already model bones, four slots, none without weights.
    pub(super) fn body(bytes: &[u8]) -> Option<Vec<Vertices>> {
        let m = morphic::model::decode(bytes).ok()?;
        let bones: Vec<Option<usize>> = (0..m.skeleton.bones.len()).map(Some).collect();
        Some(
            m.meshes
                .iter()
                .flat_map(|p| &p.vertex_buffers)
                .map(|vb| {
                    let mut v = Vertices::default();
                    v.positions = vb.positions.clone();
                    if !vb.weights.is_empty() {
                        v.influences = 4;
                        v.joints = vb.joints.iter().zip(&vb.weights).flat_map(|(j, _)| *j).collect();
                        v.weights = vb.joints.iter().zip(&vb.weights).flat_map(|(_, w)| *w).collect();
                    }
                    v.bones = bones.clone();
                    v
                })
                .collect(),
        )
    }
}

fn qdist(a: [f64; 4], b: [f64; 4]) -> (f64, bool) {
    let d = |s: f64| (0..4).map(|i| (a[i] - s * b[i]).abs()).fold(0.0, f64::max);
    (d(1.0).min(d(-1.0)), d(1.0) > d(-1.0))
}

/// How far `inv * pose` is from identity, in rotation and in position.
fn off_identity(inv: &[f32; 12], p: [f64; 3], q: [f64; 4]) -> (f64, f64) {
    let pose = BonePose { position: p.map(|x| x as f32), rotation: q.map(|x| x as f32), scale: 1.0 }.matrix();
    let (a, b) = (inv.map(f64::from), pose.map(f64::from));
    let (mut rot, mut pos) = (0.0f64, 0.0f64);
    for r in 0..3 {
        for c in 0..4 {
            let mut x = (0..3).map(|k| a[4 * r + k] * b[4 * k + c]).sum::<f64>();
            if c == 3 {
                x += a[4 * r + 3];
                pos = pos.max(x.abs());
            } else {
                rot = rot.max((x - if r == c { 1.0 } else { 0.0 }).abs());
            }
        }
    }
    (rot, pos)
}

/// Every game model's bones, bind poses, skinned bones and hip balls for "Add physics", against the older reader.
#[test]
#[ignore = "reads the installed game"]
fn the_add_physics_page_reads_every_game_model_as_before() {
    let v = s2_vpk::VpkArchive::open(GAME).unwrap();
    let (mut models, mut bones, mut flips, mut skin_same, mut hips_same, mut hips_n) = (0, 0, 0, 0, 0, 0);
    let (mut dp, mut dq) = (0.0f64, 0.0f64);
    // Against the meshes' stored inverse bind poses: (old rotation, old position, new rotation, new position).
    let mut stored = [0.0f64; 4];
    let mut stored_n = 0;
    let mut only_new: BTreeMap<String, usize> = BTreeMap::new();
    let mut only_old: BTreeMap<String, usize> = BTreeMap::new();
    let (mut gained_models, mut lost_models, mut unread_models) = (0, 0, 0);
    let mut lines: Vec<String> = Vec::new();
    let mut refused: Vec<String> = Vec::new();
    for e in v.entries().iter().filter(|e| e.path().ends_with(".vmdl_c")) {
        let (p, b) = (e.path(), v.read(e).unwrap());
        let Some(ob) = old::bones(&b).filter(|x| x.len() > 1) else { continue };
        let model = match parse(&b).and_then(|m| Skel::read(&m).map(|s| (m, s))) {
            Ok(x) => x,
            Err(x) => {
                refused.push(format!("{p}: {x}"));
                continue;
            }
        };
        let (m, sk) = model;
        models += 1;
        assert_eq!(sk.names, ob.iter().map(|x| x.0.clone()).collect::<Vec<_>>(), "{p}");
        assert_eq!(sk.parents.iter().map(|x| x.map_or(-1, |p| p as i32)).collect::<Vec<_>>(), ob.iter().map(|x| x.1).collect::<Vec<_>>(), "{p}");
        for (name, _, op, oq) in &ob {
            let (np, nq) = pose(&sk, name).unwrap();
            dp = dp.max((0..3).map(|k| (op[k] - np[k]).abs()).fold(0.0, f64::max));
            let (d, flip) = qdist(*oq, nq);
            dq = dq.max(d);
            flips += usize::from(flip);
            bones += 1;
        }
        for mesh in m.meshes() {
            let Ok(ms) = mesh.skeleton() else { continue };
            for mb in &ms.bones {
                let Some(i) = sk.position(&mb.name) else { continue };
                let (np, nq) = pose(&sk, &mb.name).unwrap();
                let (o, n) = (off_identity(&mb.inv_bind_pose, ob[i].2, ob[i].3), off_identity(&mb.inv_bind_pose, np, nq));
                let scale = 1.0 + (0..3).map(|k| np[k].abs()).fold(0.0, f64::max);
                stored = [stored[0].max(o.0), stored[1].max(o.1 / scale), stored[2].max(n.0), stored[3].max(n.1 / scale)];
                stored_n += 1;
            }
        }
        let new_body = body_vertices(&m).unwrap_or_else(|x| panic!("{p}: {x}"));
        let old_body = old::body(&b);
        let new_skin = skinned_bones(&new_body, &sk.names);
        let old_skin = old_body.as_ref().and_then(|o| skinned_bones(o, &sk.names));
        unread_models += usize::from(old_skin.is_none() && new_skin.is_some());
        // The page's own reply against the old rule: no skin read means every bone.
        let n: HashSet<String> = offer(&b).unwrap_or_else(|x| panic!("{p}: {x}")).bones.into_iter().filter(|x| x.skinned).map(|x| x.name).collect();
        let o: HashSet<String> = sk.names.iter().filter(|n| old_skin.as_ref().is_none_or(|s| s.contains(*n))).cloned().collect();
        if n == o {
            skin_same += 1;
        } else {
            // Why, from the first buffer where only one side sees the bone: the slots each side read there.
            let seen =
                |x: &Vertices, i: usize| (0..x.len()).any(|v| (0..x.influences).any(|k| x.influence(v, k).is_some_and(|(b, w)| b == Some(i) && w > 0.05)));
            let why = |bone: &str| {
                if old_skin.is_none() {
                    let kinds: std::collections::BTreeSet<usize> = new_body.iter().map(|x| x.influences).collect();
                    return match old_body {
                        None => "the old reader read no mesh, so every bone was offered".to_string(),
                        Some(_) => format!("the old reader read no weights, so every bone was offered; slots per buffer now {kinds:?}"),
                    };
                }
                let Some(i) = sk.position(bone) else { return "no such bone".to_string() };
                let Some(ob) = old_body.as_ref().filter(|o| o.len() == new_body.len()) else { return "other meshes".to_string() };
                match new_body.iter().zip(ob).find(|(x, y)| seen(x, i) != seen(y, i)) {
                    Some((x, y)) => match (x.influences, y.influences) {
                        (1, 0) => "one bone and no weights, read as unskinned".into(),
                        (n, 0) if x.bones.contains(&None) => format!("{n} weighted slots, read without weights: the mesh's remap run holds a bone -1"),
                        (n, 0) => format!("{n} weighted slots, read without weights"),
                        (8, 4) => "eight slots, the old reader kept the top four".into(),
                        (n, m) => format!("{n} slots against {m}"),
                    },
                    None => "other".into(),
                }
            };
            let mut a: Vec<&String> = n.difference(&o).collect();
            let mut c: Vec<&String> = o.difference(&n).collect();
            a.sort();
            c.sort();
            for x in &a {
                *only_new.entry(why(x)).or_default() += 1;
            }
            for x in &c {
                *only_old.entry(why(x)).or_default() += 1;
            }
            gained_models += usize::from(!a.is_empty());
            lost_models += usize::from(!c.is_empty());
            let shown = |v: &[&String]| if v.len() > 12 { format!("{} bones, {:?} ...", v.len(), &v[..12]) } else { format!("{v:?}") };
            lines.push(format!("{p}: offered {} of {} before, {} now; only now {}, only before {}", o.len(), sk.names.len(), n.len(), shown(&a), shown(&c)));
        }
        // Hip balls on the model's own physics, from either reading of the skin.
        if let (Some(fe), Some(old_body)) = (fe_value(&b), old_body.as_ref()) {
            let balls = |verts: &[Vertices]| {
                let mut f = fe.clone();
                add_hips(&mut f, verts, &sk.names).unwrap();
                list(&f, RIGIDS[1]).to_vec()
            };
            let (n, o) = (balls(&new_body), balls(old_body));
            if n.len() != list(&fe, RIGIDS[1]).len() || o.len() != n.len() {
                hips_n += 1;
                if n == o {
                    hips_same += 1;
                } else {
                    let c = |x: &[Value]| x.iter().skip(list(&fe, RIGIDS[1]).len()).map(|s| floats(get(s, "vSphere").unwrap())).collect::<Vec<_>>();
                    lines.push(format!("{p}: hip balls {:?} -> {:?}", c(&o), c(&n)));
                }
            }
        }
    }
    eprintln!("models {models}, bones {bones}: largest position change {dp:.2e}, rotation {dq:.2e}, sign flips {flips}");
    eprintln!(
        "against the stored inverse bind poses ({stored_n} mesh bones): old rotation {:.2e} position {:.2e}, new rotation {:.2e} position {:.2e}",
        stored[0], stored[1], stored[2], stored[3]
    );
    let (gained, lost) = (only_new.values().sum::<usize>(), only_old.values().sum::<usize>());
    eprintln!("bones offered the same in {skin_same} of {models}; gained {gained} in {gained_models} models {only_new:?}; lost {lost} in {lost_models} models {only_old:?}");
    eprintln!("models whose skin only the new reader reads: {unread_models}");
    eprintln!("hip balls placed in {hips_n} models, the same in {hips_same}");
    eprintln!("refused by s2-model: {}", refused.len());
    for l in refused.iter().chain(&lines) {
        eprintln!("  {l}");
    }
    assert!(models > 200 && refused.is_empty() && hips_same == hips_n);
    assert!(only_old.keys().all(|k| k.contains("every bone was offered")), "{only_old:?}");
    // The older reader leaves bone scales out of positions; a flipped sign is the same turn.
    assert!(dp < 0.04 && dq < 1e-5, "{dp} {dq}");
    assert!(only_new.keys().all(|k| k.contains("no weights") || k.contains("top four") || k.contains("bone -1")), "{only_new:?}");
    // Exact for the game build of 2026-12: a loss in a model the old reader could not read looks like any other.
    assert_eq!((models, bones, skin_same), (258, 25_697, 169));
    assert_eq!((gained, gained_models, lost, lost_models), (342, 59, 714, 30));
}

/// A bone's scale moves its children; its own turn stays a turn.
#[test]
fn a_scaled_bone_keeps_its_turn() {
    let turn = [0.36, 0.48, 0.0, 0.8];
    let at = |scale| Skel { names: vec!["a".into()], parents: vec![None], poses: vec![BonePose { position: [1.0, 2.0, 3.0], rotation: turn, scale }] };
    for scale in [1.0, 0.5, 1.25] {
        let (p, q) = pose(&at(scale), "a").unwrap();
        assert_eq!(p, [1.0, 2.0, 3.0]);
        assert!(qdist(q, turn.map(f64::from)).0 < 1e-6, "scale {scale}: {q:?}");
    }
}
