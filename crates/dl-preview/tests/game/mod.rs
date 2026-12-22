//! The installed game as a source of files, and the parts of a `.glb`.

#![allow(dead_code, reason = "each test file uses a part")]

use dl_preview::{FileResolver, ResourceSource};
use serde_json::Value;

pub struct Game(pub s2_vpk::VpkArchive);

impl Game {
    pub fn open() -> Option<Self> {
        let corpus = s2_testkit::Corpus::open()?;
        Some(Self(s2_vpk::VpkArchive::open(corpus.install().game_vpk()).expect("the game's archive")))
    }
}
impl FileResolver for Game {
    fn resolve(&self, path: &str) -> Option<Vec<u8>> {
        self.0.read(self.0.get(path)?).ok()
    }
}
impl ResourceSource for Game {
    fn list_files(&self, dir: &str, suffix: &str) -> Vec<String> {
        let inside = |p: &str| p.strip_prefix(dir).and_then(|r| r.strip_prefix('/')).is_some_and(|r| !r.contains('/'));
        self.0.entries().iter().map(|e| e.path()).filter(|p| p.ends_with(suffix) && inside(p)).map(String::from).collect()
    }
    fn contains(&self, path: &str) -> bool {
        self.0.get(path).is_some()
    }
}

/// The JSON and the binary part.
pub fn chunks(glb: &[u8]) -> (Value, &[u8]) {
    let n = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    (serde_json::from_slice(&glb[20..20 + n]).unwrap(), &glb[28 + n..])
}

/// The rows of an accessor, integers as numbers and normalised ones as fractions.
pub fn accessor(j: &Value, bin: &[u8], index: &Value) -> Vec<Vec<f64>> {
    let a = &j["accessors"][index.as_u64().unwrap() as usize];
    let v = &j["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
    let width = match a["type"].as_str().unwrap() {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        "MAT4" => 16,
        t => panic!("{t}"),
    };
    let kind = a["componentType"].as_u64().unwrap();
    let size = match kind {
        5121 => 1,
        5123 => 2,
        _ => 4,
    };
    let full = if a["normalized"] == true { [255.0, 65535.0][size / 2] } else { 1.0 };
    let at = (v["byteOffset"].as_u64().unwrap_or(0) + a["byteOffset"].as_u64().unwrap_or(0)) as usize;
    let stride = v["byteStride"].as_u64().map_or(size * width, |s| s as usize);
    let one = |o: usize| match kind {
        5121 => f64::from(bin[o]) / full,
        5123 => f64::from(u16::from_le_bytes([bin[o], bin[o + 1]])) / full,
        5125 => f64::from(u32::from_le_bytes(bin[o..o + 4].try_into().unwrap())),
        5126 => f64::from(f32::from_le_bytes(bin[o..o + 4].try_into().unwrap())),
        k => panic!("component type {k}"),
    };
    (0..a["count"].as_u64().unwrap() as usize).map(|i| (0..width).map(|k| one(at + i * stride + k * size)).collect()).collect()
}
