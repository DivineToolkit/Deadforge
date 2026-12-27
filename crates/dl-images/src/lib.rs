//! Images and textures of a mod: bytes in, bytes out.

use std::fmt;

pub mod list;
pub mod material;
pub mod panorama;
pub mod picture;
pub mod retexture;
pub mod samples;

/// Why an image could not be read, sized or written.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImageError {
    /// The image at `path` cannot be read or drawn.
    Image { path: String, why: String },
    /// The same, with the size of the file.
    Preview { path: String, why: String, bytes: usize },
    /// The Panorama image at `path` takes no fill size.
    Size { path: String, why: String },
    /// The file `out` cannot be written.
    Write { out: String, why: String },
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImageError::Image { path, why } => write!(f, "{path}: {why}"),
            ImageError::Preview { path, why, bytes } => write!(f, "{path}: {why} ({bytes} bytes)"),
            ImageError::Size { path, why } => write!(f, "{path}: the image cannot be given its size: {why}"),
            ImageError::Write { out, why } => write!(f, "{out}: {why}"),
        }
    }
}

impl std::error::Error for ImageError {}

/// The app's commands answer with the text.
impl From<ImageError> for String {
    fn from(e: ImageError) -> Self {
        e.to_string()
    }
}
