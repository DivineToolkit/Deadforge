//! Textures of one colour and other plain ones the game and its engine bring along.

use serde::Serialize;

use crate::{compiled, Files};

/// A plain texture a creator can choose by what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PlainTexture {
    /// The name effects use.
    pub file: &'static str,
    pub name: &'static str,
    pub what: &'static str,
    /// How it looks, as a CSS background.
    pub look: &'static str,
    /// What a texture layer is used for with it, when that is not up to the creator.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<&'static str>,
}

const fn plain(file: &'static str, name: &'static str, what: &'static str, look: &'static str) -> PlainTexture {
    PlainTexture { file, name, what, look, layer: None }
}

const ALL: &[PlainTexture] = &[
    plain("materials/particle/status_fx/white.vtex", "White", "The particle's own colour, as a full square", "#fff"),
    plain("materials/dev/primary_black_color.vtex", "Black", "Solid black; nothing where the particle adds light", "#000"),
    plain("materials/dev/primary_black_color_alpha0.vtex", "Clear", "Fully see-through", "repeating-conic-gradient(#999 0 25%, #fff 0 50%) 0 0 / 10px 10px"),
    PlainTexture {
        layer: Some("SPRITECARD_TEXTURE_NORMALMAP"),
        ..plain("materials/default/default_normal.vtex", "Flat normal", "A surface without bumps, so light falls evenly on it", "rgb(128 128 255)")
    },
    plain("materials/particle/glows/glow01.vtex", "Soft dot", "A round spot that fades out", "radial-gradient(closest-side, #fff 25%, #000)"),
    plain("materials/particle/particle_ring_wave.vtex", "Ring", "A thin ring", "radial-gradient(closest-side, #000 74%, #fff 88%, #000)"),
    plain(
        "materials/particle/base_rope.vtex",
        "Soft strip",
        "A band with soft sides, for ropes and trails",
        "linear-gradient(90deg, #000, #fff 35% 65%, #000)",
    ),
];

/// Those that are there.
pub fn plain_textures(files: &dyn Files) -> Vec<PlainTexture> {
    ALL.iter().filter(|t| files.has(&compiled(t.file))).copied().collect()
}
