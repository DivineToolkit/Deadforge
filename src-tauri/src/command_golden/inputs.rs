//! Fixed inputs made from the installed game: a mod, a model source, a picture and a sound.

use std::path::{Path, PathBuf};

use s2_vpk::VpkArchive;

pub const HERO_MODEL: &str = "models/heroes_staging/haze/haze.vmdl_c";
pub const SWAP_SOURCE: &str = "models/heroes_wip/ratking/ratking_minion_nibbler.vmdl_c";
pub const HUD_IMAGE: &str = "panorama/images/hud/abilities/ability_activate_psd.vtex_c";
pub const PARTICLES: &str = "particles/abilities/abrams/";

// What the scenarios pick from list replies today: a reordered list must fail, not shift the recordings.
pub const PICKED_PARTICLE: &str = "particles/abilities/abrams/abrams_ambient_book_cover_trace.vpcf_c";
pub const OTHER_PARTICLE: &str = "particles/abilities/abrams/abrams_ambient_book.vpcf_c";
pub const HERO_UI_GRAPH: &str = "animgraphs/animgraph2/hero/hero_ui.vnmgraph+haze.vnmgraph_c";
pub const MENU_SLOT_CLIP: &str = "models/heroes_staging/haze/clips/ui_shop.vnmclip";
pub const MENU_SWAP_CLIP: &str = "models/heroes_staging/haze/clips/ability_bullet_flurry.vnmclip";
pub const EMBEDDED_CLIP: &str = "models/heroes_staging/haze/clips/WallAttach_forward.vnmclip";
pub const SECOND_SLOT_CLIP: &str = "models/heroes_staging/haze/clips/ui_hero_info.vnmclip";
pub const VOICE_LINES: [&str; 3] = [
    "sounds/vo/haze/haze_desperation_power1_01.vsnd_c",
    "sounds/vo/haze/haze_desperation_power1_02.vsnd_c",
    "sounds/vo/haze/haze_desperation_power1_03.vsnd_c",
];
pub const ADDED_CHAIN: [&str; 2] = ["rider_neck_0", "rider_head"];

/// `got`, after checking it is the value the recordings were made with.
pub fn pinned(what: &str, got: &serde_json::Value, want: serde_json::Value) {
    assert!(*got == want, "{what}: picked {got}, the recordings use {want}");
}

pub struct Inputs {
    pub game: PathBuf,
    pub mod_vpk: PathBuf,
    pub source_vpk: PathBuf,
    pub png: PathBuf,
    pub wav: PathBuf,
    /// The first material the swapped-in model brings.
    pub swap_material: String,
}

impl Inputs {
    /// One line per input file: its place, size and checksum.
    pub fn describe(&self, norm: &super::normalise::Normaliser) -> String {
        let mut out = format!("swap material {}\n", self.swap_material);
        for p in [&self.game, &self.mod_vpk, &self.source_vpk, &self.png, &self.wav] {
            let b = std::fs::read(p).unwrap();
            out.push_str(&format!("{} {} {:08x}\n", norm.text(&p.display().to_string()), b.len(), crc32fast::hash(&b)));
        }
        out
    }
}

pub fn read(v: &VpkArchive, path: &str) -> Vec<u8> {
    v.read(v.get(path).unwrap_or_else(|| panic!("{path}: not in the game"))).unwrap()
}

pub fn sorted(v: &VpkArchive, prefix: &str, suffix: &str) -> Vec<String> {
    let mut out: Vec<String> = v.entries().iter().map(|e| e.path().to_owned()).filter(|p| p.starts_with(prefix) && p.ends_with(suffix)).collect();
    out.sort_unstable();
    out
}

/// Writes every input into `dir`.
pub fn make(game_vpk: &Path, dir: &Path) -> Inputs {
    let game = VpkArchive::open(game_vpk).unwrap();
    std::fs::create_dir_all(dir.join("mod")).unwrap();
    // A mod made with an earlier build: the hero's menu cameras moved, plus untouched game files.
    let mut files = vec![(HERO_MODEL.to_string(), moved_cameras(&read(&game, HERO_MODEL)))];
    for (prefix, suffix, n) in [(PARTICLES, ".vpcf_c", 3), ("panorama/images/hud/", ".vtex_c", 2), ("sounds/vo/haze/", ".vsnd_c", 2)] {
        files.extend(sorted(&game, prefix, suffix).into_iter().take(n).map(|p| (p.clone(), read(&game, &p))));
    }
    let mod_vpk = dir.join("mod").join("pak99_dir.vpk");
    s2_vpk::write_vpk(&mod_vpk, &files).unwrap();
    let g = dl_vfx::model_swap::gather(SWAP_SOURCE, SWAP_SOURCE, |p| game.get(p).and_then(|e| game.read(e).ok())).unwrap();
    let swap_material = g.files.keys().find(|p| p.ends_with(".vmat_c")).unwrap().clone();
    let source_vpk = dir.join("source_dir.vpk");
    s2_vpk::write_vpk(&source_vpk, &g.files.into_iter().collect::<Vec<_>>()).unwrap();
    let png = dir.join("picture.png");
    std::fs::write(&png, picture()).unwrap();
    let wav = dir.join("tone.wav");
    std::fs::write(&wav, tone()).unwrap();
    Inputs { game: game_vpk.to_path_buf(), mod_vpk, source_vpk, png, wav, swap_material }
}

/// The model with its first menu camera moved 10 units along x.
fn moved_cameras(vmdl_c: &[u8]) -> Vec<u8> {
    use s2_kv3::{Number, Path as KvPath, Value};
    let res = s2_resource::Resource::parse(vmdl_c).unwrap();
    for (bi, b) in res.blocks().iter().enumerate() {
        if b.kind != s2_resource::FourCC::MDAT && b.kind != s2_resource::FourCC::DATA {
            continue;
        }
        let Some(bytes) = res.block(bi) else { continue };
        let Ok(v) = s2_kv3::decode_with(bytes, s2_kv3::DecodeOptions::lenient(None)).map(|d| d.to_value()) else { continue };
        let Some(Value::Array(list)) = v.get("m_attachments") else { continue };
        let Some((ai, x)) = list.iter().enumerate().find_map(|(ai, a)| {
            let v = a.get("value")?;
            let name = v.get("m_name")?.as_str()?.to_ascii_lowercase();
            ["near_", "far_", "gunaim_", "portrait_camera"].iter().any(|p| name.starts_with(p)).then_some(())?;
            let Some(Value::Array(offs)) = v.get("m_vInfluenceOffsets") else { return None };
            let x = match offs.first()? {
                Value::Array(xyz) => xyz.first()?.as_f64()?,
                _ => return None,
            };
            Some((ai, x))
        }) else {
            continue;
        };
        let mended = s2_kv3::mended(bytes).unwrap();
        let path = KvPath::root().key("m_attachments").index(ai).key("value").key("m_vInfluenceOffsets").index(0).index(0);
        let patched = s2_kv3::patch::set_numbers(mended.as_deref().unwrap_or(bytes), &[(path, Number::Double(x + 10.0))]).unwrap();
        let mut buf = res.to_buf();
        buf.replace(bi, patched.bytes).unwrap();
        return buf.encode();
    }
    panic!("no menu camera in the model");
}

/// A fixed 256x256 picture with a gradient alpha.
fn picture() -> Vec<u8> {
    let img = image::RgbaImage::from_fn(256, 256, |x, y| image::Rgba([x as u8, y as u8, 128, (x ^ y) as u8]));
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

/// Half a second of a 441 Hz square wave: 44.1 kHz, mono, 16-bit PCM.
fn tone() -> Vec<u8> {
    let rate = 44_100u32;
    let samples: Vec<i16> = (0..rate / 2).map(|i| if (i / 50) % 2 == 0 { 8000 } else { -8000 }).collect();
    let data = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// Whether `ffmpeg` runs, which today's code needs for a sound that is not an MP3.
pub fn has_ffmpeg() -> bool {
    std::process::Command::new("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success())
}

#[test]
fn the_tone_is_a_valid_wav() {
    let w = tone();
    assert_eq!(&w[..4], b"RIFF");
    assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize, w.len() - 8);
    assert_eq!(w.len(), 44 + 44_100);
    assert_eq!(tone(), w);
}
