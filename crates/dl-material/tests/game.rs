//! The rules against the installed game: `cargo test -p dl-material --release -- --ignored --nocapture`.

use std::collections::BTreeMap;

use dl_material::{settle, Rule, PBR};
use s2_material::shader::ShaderInfo;
use s2_material::{Kind, Material, Value};
use s2_testkit::Corpus;
use s2_vpk::VpkArchive;

#[test]
#[ignore = "reads the installed game"]
fn the_rules_are_those_of_the_shader() {
    let install = Corpus::open().unwrap().install().clone();
    let shaders = [install.root().join("game/citadel"), install.core_dir().to_path_buf()].map(|d| VpkArchive::open(d.join("shaders_pc_dir.vpk")).unwrap());
    let info = ShaderInfo::load(&shaders.each_ref(), "pbr.vfx").unwrap();
    let own = info.rules.iter().map(|r| (r.rule.as_str(), r.extra[0] as usize, r.features.iter().map(String::as_str).collect::<Vec<_>>()));
    let known = PBR.map(|r| match r {
        Rule::Allow(n, f) => ("VFX_RULE_ALLOW_NUM", n, f.to_vec()),
        Rule::Requires(n, f) => ("VFX_RULE_REQUIRES", n, f.to_vec()),
    });
    assert_eq!(own.collect::<Vec<_>>(), known);
    // The table takes every feature as on or off.
    assert!(info.features.iter().filter(|f| f.max > 1).all(|f| f.name == "F_JITTER_VERTICES"));
}

/// The counts are those of the engine's own function over the files of build 27545739, plus the two outlines 27678042 added.
#[test]
#[ignore = "reads every material of the installed game"]
fn as_many_materials_lose_a_feature_as_in_the_engine() {
    let install = Corpus::open().unwrap().install().clone();
    let pack = VpkArchive::open(install.game_vpk()).unwrap();
    let (mut materials, mut lost) = (0, BTreeMap::new());
    for e in pack.entries().iter().filter(|e| e.path().ends_with(".vmat_c")) {
        let bytes = pack.read(e).unwrap();
        let mut m = Material::parse(&bytes).unwrap();
        let off = settle(&mut m).unwrap();
        assert!(off.iter().all(|(f, _)| m.get(Kind::Int, f) == Some(Value::Int(0))), "{}", e.path());
        materials += usize::from(!off.is_empty());
        off.into_iter().for_each(|(f, _)| *lost.entry(f).or_insert(0) += 1);
    }
    println!("{materials} {lost:?}");
    let engine =
        [("F_DETAIL", 1), ("F_OVERRIDE_NPR_OUTLINE", 10), ("F_PAINT_VERTEX_COLORS", 3), ("F_SELF_ILLUM", 75), ("F_WRITE_DEPTH_BEFORE_ALPHA_BLENDING", 306)];
    assert_eq!((materials, lost), (392, engine.into()));
}
