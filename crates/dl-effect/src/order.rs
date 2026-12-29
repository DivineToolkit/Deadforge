//! In which order the game draws waiting sprites of the same depth: by a number of their material, the least first.

use s2_material::ComboIds;
use s2_particle::typed::{FloatSource, ObjectValue, Value};
use s2_particle::ParticleFile;

use crate::info::Blend;
use crate::open::stored;

/// How many shader files the game had loaded before that of the sprites, one number for all effects. No file holds it:
/// it is measured on pictures of the game and can change with an update. Without it they lie in the order of the file.
pub(crate) const SHADERS_BEFORE: Option<u64> = Some(6);
/// The `ClientVersion` of the game on those pictures.
pub(crate) const MEASURED_IN: u32 = 6916;

/// What a renderer turns on in the shader of the sprites.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Features {
    pub trail: bool,
    pub normal: bool,
    pub motion: bool,
    /// Textures over the first, at most 4.
    pub layers: u64,
    pub harmonics: bool,
    pub reverse_depth: bool,
    pub no_depth: bool,
    pub mod2x: bool,
    pub lighten: bool,
    pub refract: bool,
    pub hsv: bool,
}

impl Features {
    /// Of a renderer as particles.dll `2D1AE0` sets it up; `None` for one with a shader of its own.
    pub fn of(file: &ParticleFile, index: usize, strip: bool, blend: Blend) -> Option<Features> {
        let on = |field: &str| matches!(stored(file, index, field), Some(Value::Bool(true)));
        if matches!(stored(file, index, "m_nShaderType"), Some(Value::Enum(e)) if e.value != 0) {
            return None;
        }
        let kinds: Vec<i64> = match stored(file, index, "m_vecTexturesInput") {
            Some(Value::List(all)) => all.iter().filter_map(kind).collect(),
            _ => Vec::new(),
        };
        let has = |k: i64| kinds.contains(&k);
        let own = kinds.iter().filter(|k| **k < 5).count() as u64;
        let sums = blend == Blend::Lighten;
        let no_depth = !sums && on("m_bDisableZBuffering");
        let all = Features {
            trail: strip,
            normal: !strip && has(5),
            motion: has(6),
            layers: own.saturating_sub(1).min(4),
            harmonics: [7, 8, 9].into_iter().all(has),
            reverse_depth: !sums && !no_depth && on("m_bReverseZBuffering"),
            no_depth,
            mod2x: blend == Blend::Mod2x,
            lighten: sums,
            refract: on("m_bRefract"),
            hsv: matches!(stored(file, index, "m_nHSVShiftControlPoint"), Some(Value::Int(p)) if p >= 0),
        };
        Some(all.settled())
    }

    /// Without what the shader's rules turn off, in their order.
    fn settled(mut self) -> Features {
        self.harmonics &= !self.normal;
        self.trail &= !self.normal && !self.harmonics;
        self.refract &= !self.normal && !self.harmonics;
        self.harmonics &= self.layers == 0;
        self
    }

    /// The numbers of the material's features and of its vertex and pixel program. A test holds them against the game's shader.
    fn combos(self) -> [u64; 3] {
        let sum = |all: &[(bool, u64)]| all.iter().filter(|a| a.0).map(|a| a.1).sum::<u64>();
        let Features { trail, normal, motion, layers, harmonics, reverse_depth, no_depth, mod2x, lighten, refract, hsv } = self;
        let states = [(reverse_depth, 80), (no_depth, 160), (mod2x, 320), (lighten, 640), (refract, 1280), (hsv, 2560)];
        [
            sum(&[(trail, 1), (normal, 2), (motion, 4), (harmonics, 40)]) + 8 * layers + sum(&states),
            sum(&[(trail, 4), (normal, 8), (motion, 16), (harmonics, 32), (refract, 64)]) + 128 * layers,
            sum(&[(trail, 4), (normal, 8), (refract, 16), (motion, 32), (hsv, 64), (harmonics, 128)]) + 256 * layers,
        ]
    }

    /// What the game sorts by, as much of it as counts.
    pub fn key(self, shaders_before: u64) -> u64 {
        let [features, vs, ps] = self.combos();
        ComboIds::new(features, vs, ps).sort_key(shaders_before)
    }
}

/// What else of a renderer counts, after its features (`2D12D0`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Flags {
    pub crops: bool,
    pub feathers: bool,
    pub lit: bool,
}

impl Flags {
    pub fn of(file: &ParticleFile, index: usize, crops: bool, feathers: bool) -> Flags {
        // One that is worked out as it plays: no effect of the game has it at 0.
        let lit = match stored(file, index, "m_flDiffuseAmount") {
            Some(Value::FloatInput(i)) => !matches!(i.source, FloatSource::Literal(v) if v <= 0.0),
            _ => true,
        };
        Flags { crops, feathers, lit }
    }

    /// The last 16 bits of what the game sorts by.
    pub fn low(self) -> u64 {
        let f = u64::from(self.crops) + 2 * u64::from(self.feathers) + 4 * u64::from(self.lit);
        let y = 0xBF58_476D_1CE4_E5B9_u64.wrapping_mul(f);
        let z = (y ^ (y >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) & 0xFFFF
    }
}

/// The kind of a texture that is on.
fn kind(entry: &Value) -> Option<i64> {
    let Value::Object(o) = entry else { return None };
    let on = !matches!(o.get("m_bEnabled"), Some(Value::Bool(false)));
    on.then(|| number(o, "m_nTextureType"))
}

fn number(o: &ObjectValue, field: &str) -> i64 {
    match o.get(field) {
        Some(Value::Enum(e)) => e.value,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::info::{Draws, Renderer};
    use crate::open::{order_of_systems, rests_on_number, take_turns, BY_FLAGS, PLAIN};
    use crate::testutil::{arr, class, effect, int, num, obj, yes};
    use s2_kv3::{Node, Val, WireType};

    const NONE: Features = Features {
        trail: false,
        normal: false,
        motion: false,
        layers: 0,
        harmonics: false,
        reverse_depth: false,
        no_depth: false,
        mod2x: false,
        lighten: false,
        refract: false,
        hsv: false,
    };
    const SMOKE: Features = Features { layers: 1, ..NONE };
    const SPLATTER: Features = Features { normal: true, ..SMOKE };
    const BODY: Features = Features { layers: 2, ..NONE };

    const KNOWN: [(&str, usize, [u64; 3]); 19] = [
        ("abilities/nano/nano_cat_form_start_glow", 0, [0, 0, 0]),
        ("abilities/nano/nano_cat_form_start_smoke_instant", 0, [8, 128, 256]),
        ("npc/tier3boss/tier3_boss_death_smoke", 0, [0, 0, 0]),
        ("npc/tier3boss/tier3_boss_death_emissive_stretch", 0, [9, 132, 260]),
        ("generic/koth_comet_drop_endcap_dark_stretch", 0, [9, 132, 260]),
        ("generic/koth_comet_drop_endcap_pulse", 0, [16, 256, 512]),
        ("abilities/shiv/shiv_transform_leap_impact_beam", 1, [1, 4, 4]),
        ("abilities/familiar/familiar_naptime_spotlight_glow", 2, [8, 128, 256]),
        ("abilities/abrams/abrams_leap_impact_paper", 0, [2, 8, 8]),
        ("abilities/abrams/abrams_leap_impact_beam", 0, [17, 260, 516]),
        ("modifiers/electric_ball_main", 0, [160, 0, 0]),
        ("abilities/rupture_a0", 0, [320, 0, 0]),
        ("abilities/pocket/pocket_affliction_aoe_splatter", 0, [10, 136, 264]),
        ("abilities/pocket/pocket_affliction_aoe_splatter_body", 0, [10, 136, 264]),
        ("abilities/pocket/pocket_affliction_aoe_miasma", 0, [8, 128, 256]),
        ("abilities/pocket/pocket_affliction_aoe_pulse", 0, [8, 128, 256]),
        ("abilities/pocket/pocket_affliction_aoe_body_cast", 0, [16, 256, 512]),
        ("abilities/pocket/pocket_affliction_aoe_ring", 0, [0, 0, 0]),
        ("abilities/space_laser_glow_e", 0, [320, 0, 0]),
    ];

    #[test]
    fn the_keys_are_those_worked_out_from_the_game() {
        let of = |f: Features| (f.combos(), f.key(0));
        assert_eq!(of(SMOKE), ([8, 128, 256], 0x5d21_c6bc_19e5));
        assert_eq!(of(SPLATTER), ([10, 136, 264], 0xb8a5_6e91_c312));
        assert_eq!(of(BODY), ([16, 256, 512], 0xf4f3_ad4d_1b30));
        assert_eq!(of(NONE), ([0, 0, 0], 0x66d8_16a4_e9f6));
        assert_eq!(Features { trail: true, ..NONE }.combos(), [1, 4, 4]);
        let first: Vec<u64> = (0..64).filter(|n| SPLATTER.key(*n) < SMOKE.key(*n)).collect();
        let known =
            [1, 4, 5, 6, 7, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 26, 27, 28, 30, 34, 36, 43, 44, 47, 48, 50, 52, 53, 56, 57, 59, 60, 61, 62];
        assert_eq!(first, known);
    }

    #[test]
    fn the_flags_count_as_the_game_counts_them() {
        let of = |f: u32| Flags { crops: f & 1 > 0, feathers: f & 2 > 0, lit: f & 4 > 0 };
        assert_eq!([0, 1, 2, 3, 4, 6, 5, 7].map(|f| of(f).low()), [0, 1509, 5258, 10480, 10516, 13164, 17884, 57108]);
        let lit = |more: Vec<(&'static str, Node)>| {
            let bytes = effect(vec![("m_Renderers", arr(vec![class("C_OP_RenderSprites", more)]))]);
            Flags::of(&ParticleFile::read(&bytes).unwrap(), 0, false, false).lit
        };
        assert!(lit(vec![]), "as the game has it when nothing is said");
        assert!(!lit(vec![("m_flDiffuseAmount", num(0.0))]) && lit(vec![("m_flDiffuseAmount", num(0.5))]));
    }

    #[test]
    fn the_flags_decide_among_those_with_the_same_features() {
        let of = |system, features, flags| Renderer { system, features: Some(features), flags, late: true, draws: Draws::Sprites, ..PLAIN };
        let [none, lit] = [Flags::default(), Flags { lit: true, ..Flags::default() }];
        let turns = |mut all: [Renderer; 2]| {
            take_turns(&mut all, |_| 1, SHADERS_BEFORE);
            all.map(|r| r.turn)
        };
        let told = |all: &[Renderer]| order_of_systems(all, |_| 1, SHADERS_BEFORE).remove(0);
        let two = [of(0, SMOKE, lit), of(1, SMOKE, none)];
        assert!(told(&two).ends_with(BY_FLAGS) && !told(&two).contains("a guess"));
        assert!(!rests_on_number(&two, |_| 1, SHADERS_BEFORE), "whatever else was loaded");
        assert_eq!(turns(two), [1, 0]);
        let features_first = [of(0, SMOKE, lit), of(1, NONE, none)];
        assert!(!told(&features_first).contains(BY_FLAGS));
        assert_eq!(turns(features_first), [0, 1]);
        assert!(told(&[of(0, SMOKE, lit), of(1, SMOKE, lit)]).contains("a guess"));
    }

    #[test]
    fn a_renderer_turns_on_what_its_file_says() {
        // Below 0: that kind, switched off.
        let entry = |k: &i64| match k {
            0.. => obj(vec![("m_nTextureType", int(*k))]),
            _ => obj(vec![("m_nTextureType", int(-k)), ("m_bEnabled", Node::new(WireType::False, Val::None))]),
        };
        let of = |strip: bool, blend: Blend, textures: &[i64], mut more: Vec<(&'static str, Node)>| {
            let entries = textures.iter().map(entry).collect();
            more.push(("m_vecTexturesInput", arr(entries)));
            let bytes = effect(vec![("m_Renderers", arr(vec![class("C_OP_RenderSprites", more)]))]);
            Features::of(&ParticleFile::read(&bytes).unwrap(), 0, strip, blend)
        };
        assert_eq!(of(false, Blend::Alpha, &[], vec![]), Some(NONE));
        assert_eq!(of(false, Blend::Alpha, &[0, 3], vec![]), Some(SMOKE));
        assert_eq!(of(false, Blend::Alpha, &[0, 5, 1], vec![]), Some(SPLATTER));
        assert_eq!(of(false, Blend::Alpha, &[-1, 0, -5, 3, -4, -6], vec![]), Some(SMOKE), "what is switched off does not count");
        assert_eq!(of(true, Blend::Alpha, &[0, 5, 0, 1], vec![]), Some(Features { trail: true, ..BODY }), "a trail has no map of normals");
        assert_eq!(of(false, Blend::Add, &[0; 9], vec![]), Some(Features { layers: 4, ..NONE }));
        assert_eq!(
            of(true, Blend::Alpha, &[0, 0, 6, 7, 8, 9], vec![]),
            Some(Features { motion: true, ..SMOKE }),
            "off by a later rule, and what it turned off stays so"
        );
        assert_eq!(of(true, Blend::Alpha, &[0, 7, 8, 9], vec![]), Some(Features { harmonics: true, ..NONE }), "before a trail");
        assert_eq!(of(false, Blend::Alpha, &[0, 7, 8], vec![]), Some(NONE), "all three or none");
        let depth = || vec![("m_bDisableZBuffering", yes()), ("m_bReverseZBuffering", yes())];
        assert_eq!(of(false, Blend::Mod2x, &[0], depth()), Some(Features { mod2x: true, no_depth: true, ..NONE }));
        assert_eq!(of(false, Blend::Lighten, &[0], depth()), Some(Features { lighten: true, ..NONE }));
        assert_eq!(
            of(false, Blend::Alpha, &[0], vec![("m_bRefract", yes()), ("m_nHSVShiftControlPoint", int(0))]),
            Some(Features { refract: true, hsv: true, ..NONE })
        );
        assert_eq!(of(false, Blend::Alpha, &[0, 5], vec![("m_bRefract", yes())]), Some(Features { normal: true, ..NONE }));
        assert_eq!(of(false, Blend::Alpha, &[0], vec![("m_nShaderType", int(1))]), None);
    }

    #[test]
    fn the_number_decides_only_among_those_that_wait_at_one_depth() {
        let of = |system, features, late| Renderer { system, features, late, draws: Draws::Sprites, ..PLAIN };
        let turns = |shaders| {
            let mut all = [of(0, Some(BODY), true), of(1, Some(SMOKE), true), of(2, Some(SPLATTER), true), of(3, None, true), of(4, Some(SMOKE), false)];
            take_turns(&mut all, |s| s.min(1), shaders);
            all.map(|r| r.turn)
        };
        assert_eq!(turns(None), [1, 2, 3, 4, 0], "as in the file");
        assert_eq!(turns(Some(1)), [1, 3, 2, 4, 0]);
        assert_eq!(turns(Some(0)), [1, 2, 3, 4, 0]);
        let guessed = |a, b, shaders| order_of_systems(&[of(0, a, true), of(1, b, true)], |_| 1, shaders)[0].contains("a guess");
        assert!(guessed(Some(SMOKE), Some(SPLATTER), None) && !guessed(Some(SMOKE), Some(SPLATTER), Some(0)));
        assert!(guessed(Some(SMOKE), Some(SMOKE), Some(0)) && guessed(Some(SMOKE), None, Some(0)));
    }

    #[test]
    fn only_sums_and_maxima_among_their_own_kind_have_no_order() {
        let of = |system, blend, bends: bool| Renderer {
            system,
            blend,
            late: true,
            draws: Draws::Sprites,
            refract: bends.then_some(crate::info::Refract { solid: false }),
            ..PLAIN
        };
        let guessed = |a, b| order_of_systems(&[a, b], |_| 1, None).iter().any(|u| u.contains("a guess"));
        assert!(!guessed(of(0, Blend::Add, false), of(1, Blend::Add, false)) && !guessed(of(0, Blend::Lighten, false), of(1, Blend::Lighten, false)));
        assert!(!guessed(of(0, Blend::Add, true), of(1, Blend::Add, true)), "both bend the same picture");
        assert!(guessed(of(0, Blend::Add, true), of(1, Blend::Add, false)) && guessed(of(0, Blend::Add, false), of(1, Blend::Lighten, false)));
        assert!(!guessed(of(0, Blend::Add, true), of(0, Blend::Alpha, false)), "one system has its own order");
    }

    const TRAIL: Features = Features { trail: true, ..NONE };
    /// The children of the test effect, the one underneath first, as four runs of the game drew them.
    const NINE: [(&str, Features); 9] = [
        ("nova", SPLATTER),
        ("darks_stretch", TRAIL),
        ("shockwave_ring", BODY),
        ("rays", SMOKE),
        ("sparks", Features { layers: 2, ..TRAIL }),
        ("smoke", NONE),
        ("emissive_stretch", Features { layers: 1, ..TRAIL }),
        ("loop", Features { no_depth: true, ..NONE }),
        ("flash", Features { normal: true, ..NONE }),
    ];

    #[test]
    fn nine_kinds_lie_as_the_game_drew_them() {
        let mut all: Vec<Renderer> =
            NINE.iter().rev().enumerate().map(|(system, (_, f))| Renderer { system, features: Some(*f), late: true, draws: Draws::Sprites, ..PLAIN }).collect();
        take_turns(&mut all, |_| 1, SHADERS_BEFORE);
        assert_eq!(all.iter().map(|r| r.turn).collect::<Vec<_>>(), [8, 7, 6, 5, 4, 3, 2, 1, 0]);
        assert!(order_of_systems(&all, |_| 1, SHADERS_BEFORE).iter().all(|u| !u.contains("a guess")));
    }

    /// Effects of the game itself. A pair with one that multiplies tells nothing: that is under the others whatever its key.
    #[test]
    fn eight_pairs_lie_as_the_game_drew_them() {
        let [trail, more, most] = [0, 1, 2].map(|layers| Features { layers, ..TRAIL });
        let [flat, near] = [Features { normal: true, ..NONE }, Features { no_depth: true, ..NONE }];
        let under = [(SMOKE, NONE), (trail, SMOKE), (trail, more), (trail, NONE), (BODY, NONE), (BODY, SMOKE), (most, flat), (NONE, near)];
        let key = |f: Features| f.key(SHADERS_BEFORE.unwrap());
        assert!(under.iter().all(|(a, b)| key(*a) < key(*b)));
        assert!(key(SPLATTER) < key(SMOKE), "strands under the smoke");
    }

    #[test]
    fn what_no_picture_settled_stays_a_guess() {
        let of = |system, features| Renderer { system, features, late: true, draws: Draws::Sprites, ..PLAIN };
        let guessed = |a, b| order_of_systems(&[of(0, a), of(1, b)], |_| 1, SHADERS_BEFORE)[0].contains("a guess");
        assert!(!guessed(Some(SMOKE), Some(NONE)));
        assert!(guessed(Some(SMOKE), None) && guessed(Some(SMOKE), Some(SMOKE)));
    }

    #[test]
    fn a_file_that_plays_twice_is_drawn_as_it_was_added() {
        let of = |system, entry| Renderer { system, entry: Some(entry), features: Some(SMOKE), late: true, draws: Draws::Sprites, ..PLAIN };
        let guessed = |a, b| order_of_systems(&[a, b], |_| 1, SHADERS_BEFORE)[0].contains("a guess");
        assert!(!guessed(of(0, (0, 1)), of(1, (0, 1))));
        assert!(guessed(of(0, (0, 0)), of(1, (0, 1))), "another renderer of the file");
        assert!(guessed(of(0, (0, 0)), of(1, (1, 0))), "another file");
        let mut two = [of(0, (0, 0)), of(1, (0, 0))];
        take_turns(&mut two, |_| 1, SHADERS_BEFORE);
        assert_eq!(two.map(|r| r.turn), [0, 1]);
    }

    #[test]
    fn one_that_multiplies_is_under_all_others() {
        let times = |system, features, bends: bool| Renderer {
            system,
            features,
            blend: Blend::Mod2x,
            late: true,
            draws: Draws::Sprites,
            refract: bends.then_some(crate::info::Refract { solid: false }),
            ..PLAIN
        };
        let other = Renderer { system: 1, features: Some(SMOKE), late: true, draws: Draws::Sprites, ..PLAIN };
        let of = |a, b| order_of_systems(&[a, b], |_| 1, SHADERS_BEFORE);
        let guessed = |a, b| of(a, b).iter().any(|u| u.contains("a guess"));
        let own = Some(Features { mod2x: true, ..NONE });
        assert!(!guessed(times(0, own, false), other.clone()));
        assert!(!guessed(times(0, Some(SMOKE), false), other.clone()), "even with the same key");
        assert!(guessed(times(0, None, false), other.clone()), "a shader of its own");
        assert!(guessed(times(0, Some(SMOKE), true), other), "one that bends has no such rule");
        assert!(of(times(0, own, false), times(1, own, false)).is_empty(), "products have no order");
    }

    /// The packs that were in the game when those pictures were taken: B lists the children the other way round, C has one more.
    #[test]
    fn the_test_effect_lies_as_the_game_drew_it() {
        let at = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        for pack in ["a", "b", "c"] {
            let files = std::sync::Arc::new(Pack(s2_vpk::VpkArchive::open(at.join(format!("order-{pack}_dir.vpk"))).unwrap()));
            let info = crate::Joint::open("particles/npc/tier3boss/tier3_boss_death.vpcf_c", files, None, None, crate::Role::default()).unwrap().info;
            let mut all: Vec<&Renderer> = info.renderers.iter().collect();
            all.sort_by_key(|r| r.turn);
            let name = |r: &&Renderer| {
                let path = &info.members[r.system].path;
                path.split("tier3_boss_death_").nth(1).unwrap().split('.').next().unwrap().to_owned()
            };
            // The page draws those that multiply before all others.
            all.sort_by_key(|r| r.blend != Blend::Mod2x);
            let under = ["lateral_burst"].into_iter().filter(|_| pack == "c");
            assert_eq!(all.iter().map(name).collect::<Vec<_>>(), under.chain(NINE.map(|n| n.0)).collect::<Vec<_>>(), "{pack}");
            assert!(all.iter().all(|r| r.late), "{pack}");
            assert!(!info.unproven.iter().any(|u| u.contains("a guess")), "{pack}: {:?}", info.unproven);
        }
    }

    struct Pack(s2_vpk::VpkArchive);
    impl crate::Files for Pack {
        fn read(&self, path: &str) -> Result<Vec<u8>, String> {
            self.0.read(self.0.get(path).ok_or("not found")?).map_err(|e| e.to_string())
        }
        fn has(&self, path: &str) -> bool {
            self.0.get(path).is_some()
        }
    }

    /// The same numbers as read off the files by hand.
    #[test]
    #[ignore = "reads the installed game"]
    fn renderers_of_the_game_turn_on_what_was_read_off_their_files() {
        let install = s2_testkit::Corpus::open().unwrap().install().clone();
        let pack = std::sync::Arc::new(Pack(s2_vpk::VpkArchive::open(install.game_vpk()).unwrap()));
        for (path, index, combos) in KNOWN {
            let path = format!("particles/{path}.vpcf_c");
            let info = crate::Effect::open(&path, pack.clone(), None, None, crate::Role::default()).unwrap().info;
            let r = info.renderers.iter().find(|r| r.index == index).unwrap();
            assert_eq!(r.features.map(Features::combos), Some(combos), "{path}");
        }
    }

    fn sprites_shader() -> s2_material::shader::ShaderInfo {
        let install = s2_testkit::Corpus::open().unwrap().install().clone();
        let packs = [install.root().join("game/citadel"), install.core_dir().to_path_buf()];
        let packs = packs.map(|d| s2_vpk::VpkArchive::open(d.join("shaders_pc_dir.vpk")).unwrap());
        s2_material::shader::ShaderInfo::load(&packs.each_ref(), "spritecard.vfx").unwrap()
    }

    #[test]
    #[ignore = "reads the installed game"]
    fn every_choice_counts_as_the_shader_says() {
        let info = sprites_shader();
        for bits in 0..1024_u32 {
            let on = |n: u32| bits >> n & 1 == 1;
            for layers in 0..=4 {
                let [trail, normal, motion, harmonics, reverse_depth] = [0, 1, 2, 3, 4].map(on);
                let [no_depth, mod2x, lighten, refract, hsv] = [5, 6, 7, 8, 9].map(on);
                let f = Features { trail, normal, motion, layers, harmonics, reverse_depth, no_depth, mod2x, lighten, refract, hsv };
                let set = [
                    ("F_DRAW_AS_TRAIL", trail.into()),
                    ("F_NORMAL_MAP", normal.into()),
                    ("F_MOTION_VECTORS", motion.into()),
                    ("F_TEXTURE_LAYERS", layers),
                    ("F_SPHERICAL_HARMONIC_LIGHTING", harmonics.into()),
                    ("F_REVERSE_DEPTH", reverse_depth.into()),
                    ("F_DISABLE_DEPTHTEST", no_depth.into()),
                    ("F_MOD2X", mod2x.into()),
                    ("F_LIGHTEN_MODE", lighten.into()),
                    ("F_REFRACT", refract.into()),
                    ("F_HSV_SHIFT", hsv.into()),
                ];
                let [features, vs, ps] = f.settled().combos();
                assert_eq!(info.combo_ids("Forward", &set), Some(ComboIds::new(features, vs, ps)), "{f:?}");
            }
        }
    }

    #[test]
    #[ignore = "reads the installed game"]
    fn the_features_count_as_the_shader_lists_them() {
        let info = sprites_shader();
        let (mut place, mut all) = (1, Vec::new());
        for f in &info.features {
            all.push((f.name.as_str(), place));
            place *= f.max - f.min + 1;
        }
        let one = |f: Features| f.combos()[0];
        let known = [
            ("F_DRAW_AS_TRAIL", one(Features { trail: true, ..NONE })),
            ("F_NORMAL_MAP", one(Features { normal: true, ..NONE })),
            ("F_MOTION_VECTORS", one(Features { motion: true, ..NONE })),
            ("F_TEXTURE_LAYERS", one(SMOKE)),
            ("F_SPHERICAL_HARMONIC_LIGHTING", one(Features { harmonics: true, ..NONE })),
            ("F_REVERSE_DEPTH", one(Features { reverse_depth: true, ..NONE })),
            ("F_DISABLE_DEPTHTEST", one(Features { no_depth: true, ..NONE })),
            ("F_MOD2X", one(Features { mod2x: true, ..NONE })),
            ("F_LIGHTEN_MODE", one(Features { lighten: true, ..NONE })),
            ("F_REFRACT", one(Features { refract: true, ..NONE })),
            ("F_HSV_SHIFT", one(Features { hsv: true, ..NONE })),
        ];
        assert_eq!(all, known);
        let rules: Vec<_> =
            info.rules.iter().map(|r| (r.rule.as_str(), r.extra[0], r.features.iter().map(|f| &f[2..]).collect::<Vec<_>>().join(" "))).collect();
        let [one, needs] = ["VFX_RULE_ALLOW_NUM", "VFX_RULE_REQUIRES"];
        let of = |rule, features: &str| (rule, 1, features.to_owned());
        let harmonics = "SPHERICAL_HARMONIC_LIGHTING";
        assert_eq!(
            rules,
            [
                of(one, &format!("NORMAL_MAP {harmonics} DRAW_AS_TRAIL")),
                of(one, &format!("NORMAL_MAP {harmonics} REFRACT")),
                of(needs, &format!("{harmonics} TEXTURE_LAYERS"))
            ]
        );
        assert_eq!(info.rules.last().unwrap().values, [None, Some(0)], "it needs that there are none");
    }
}
