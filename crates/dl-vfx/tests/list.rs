//! The list of effects over small VPKs made here.
#![allow(clippy::unwrap_used, reason = "a test")]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use dl_vfx::list::{Opened, VfxFile};
use dl_vfx::owner::Owners;
use s2_kv3::{Compression, Document, Header, Node, Val, Version, WireType};
use s2_particle::Format;
use s2_resource::{FourCC, ResourceBuf};
use s2_vpk::{Layers, VpkArchive};

struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!("dl-vfx-list-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn vpk(&self, name: &str, files: &[(&str, Vec<u8>)]) -> VpkArchive {
        let p = self.0.join(name);
        let files: Vec<_> = files.iter().map(|(p, b)| (p.to_string(), b.clone())).collect();
        s2_vpk::write_vpk(&p, &files).unwrap();
        VpkArchive::open(&p).unwrap()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An effect of one colour.
fn effect(red: i64) -> Vec<u8> {
    let color = [red, 40, 0].map(|v| Node::new(WireType::Int32, Val::Int(v))).to_vec();
    let class = Node::new(WireType::String, Val::String("CParticleSystemDefinition".into()));
    let version = Node::new(WireType::Int32, Val::Int(12));
    let members = [("_class", class), ("m_nBehaviorVersion", version), ("m_ConstantColor", Node::new(WireType::Array, Val::Array(color)))];
    let root = Node::new(WireType::Object, Val::Object(members.into_iter().map(|(k, n)| (k.to_owned(), n)).collect()));
    let header = Header { version: Version::V5, format: Format::Vpcf(66).guid().unwrap(), compression: Compression::None, dict_id: 0 };
    let mut buf = ResourceBuf::new(1);
    buf.push(FourCC::DATA, Document::new(header, root).encode().unwrap()).unwrap();
    buf.encode()
}

fn owners() -> Owners {
    Owners::new([("abrams", "Abrams"), ("haze", "Haze")].map(|(c, n)| (c.into(), n.into())).into(), Default::default())
}

fn named(heroes: &[&str]) -> Vec<String> {
    heroes.iter().map(|h| h.to_string()).collect()
}

/// Path, origin, hero and colours of each row.
fn short(files: &[VfxFile]) -> Vec<(&str, &str, Option<&str>, Option<usize>)> {
    let mut out: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.origin.as_str(), f.hero.as_deref(), f.colors)).collect();
    out.sort_unstable();
    out
}

const HAZE: &str = "particles/abilities/haze/smoke.vpcf_c";
const ABRAMS: &str = "particles/abrams_charge.vpcf_c";

fn game() -> Vec<(&'static str, Vec<u8>)> {
    vec![(HAZE, effect(1)), (ABRAMS, effect(2)), ("particles/hazel.vpcf_c", effect(3)), ("models/haze/a.vmdl_c", vec![1])]
}

#[test]
fn a_mod_lists_its_own_effects_and_the_games_of_its_heroes() {
    let d = Dir::new();
    let own = d.vpk("own_dir.vpk", &[("particles/bad.vpcf_c", b"junk".to_vec()), ("particles/mine.vpcf_c", effect(9))]);
    let layers = Layers::new(own, Some(d.vpk("game_dir.vpk", &game())));
    let o = Opened::new(&layers);
    assert!(!o.whole_game());
    let known = named(&["abrams", "haze"]);
    // Every effect is only for the game itself, and nobody is called `nobody`.
    let heroes = o.heroes(Some(named(&["haze", "*", "nobody"])), &[], &known);
    assert_eq!(heroes, ["haze"]);
    assert_eq!(o.heroes(None, &named(&["abrams"]), &known), ["abrams"]);
    let bad = ("particles/bad.vpcf_c", "mod", None, None);
    let mine = ("particles/mine.vpcf_c", "mod", None, Some(1));
    let all = o.effects(&heroes, &owners(), true);
    assert_eq!(short(&all), [(HAZE, "game", Some("haze"), None), bad, mine]);
    assert!(all.iter().all(|f| f.error.is_some() == (f.path == bad.0) && !f.only_edit));
    assert_eq!(short(&o.effects(&heroes, &owners(), false)), [bad, mine]);
}

#[test]
fn a_copy_of_the_games_pak_has_only_what_differs_as_the_creators() {
    let d = Dir::new();
    let mut files = game();
    files[0].1 = effect(200);
    let layers = Layers::new(d.vpk("copy_dir.vpk", &files), Some(d.vpk("game_dir.vpk", &game())));
    let o = Opened::new(&layers);
    assert!(o.whole_game());
    assert_eq!(o.own_paths().collect::<Vec<_>>(), [HAZE]);
    assert_eq!(short(&o.effects(&[], &owners(), false)), [(HAZE, "mod", None, Some(1))]);
    let every = o.heroes(Some(named(&["*"])), &[], &[]);
    let all = o.effects(&every, &owners(), false);
    assert_eq!(short(&all), [(HAZE, "mod", None, Some(1)), (ABRAMS, "game", None, None), ("particles/hazel.vpcf_c", "game", None, None)]);
}

#[test]
fn an_effect_that_only_an_edit_holds_is_the_mods() {
    let heroes = named(&["haze"]);
    let f = VfxFile::of_edit("particles/deadforge/haze_x/1.vpcf_c", &owners(), Ok(effect(5)), &heroes);
    assert_eq!((f.origin.as_str(), f.hero.as_deref(), f.colors, f.only_edit), ("mod", Some("haze"), Some(1), true));
    assert_eq!(f.size, effect(5).len() as u64);
    let gone = VfxFile::of_edit("a.vpcf_c", &owners(), Err("gone".into()), &heroes);
    assert_eq!((gone.size, gone.colors, gone.error.as_deref()), (0, None, Some("gone")));
}
