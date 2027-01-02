//! A creator's picture framed for a texture.

/// The part of a picture that fills a texture, in the picture's own pixels. It may reach past the picture.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Red, green and blue behind the picture; without it that stays clear.
    #[serde(default)]
    pub fill: Option<[u8; 3]>,
    /// Make edges crisp again where the picture is enlarged.
    #[serde(default)]
    pub sharpen: bool,
}
