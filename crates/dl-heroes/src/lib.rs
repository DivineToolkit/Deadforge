//! The hero select screen: which files make up a hero's page, their title (an SVG) and name.

use std::collections::BTreeSet;
use std::fmt;

pub mod list;
pub mod names;
#[cfg(test)]
mod tests;
pub mod text;
pub mod title;

/// Why a hero's page could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum HeroError {
    /// The file at `path` cannot be read.
    File { path: String, why: String },
    /// The game has no hero with this code name.
    Unknown(String),
    /// The game lacks what would be changed.
    Missing(&'static str),
    /// The drawing, text or font given for a title cannot be used.
    Title(String),
    /// The game's own title file cannot be written anew.
    Donor(String),
    /// The name typed for a hero cannot be used.
    Name(&'static str),
    /// The name file at `path` cannot take the name.
    NameFile { path: String, why: String },
}

impl fmt::Display for HeroError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HeroError::File { path, why } | HeroError::NameFile { path, why } => write!(f, "{path}: {why}"),
            HeroError::Unknown(code) => write!(f, "no hero called {code}"),
            HeroError::Missing(text) | HeroError::Name(text) => f.write_str(text),
            HeroError::Title(text) | HeroError::Donor(text) => f.write_str(text),
        }
    }
}

impl std::error::Error for HeroError {}

/// The app's commands answer with the text.
impl From<HeroError> for String {
    fn from(e: HeroError) -> Self {
        e.to_string()
    }
}

fn unread(path: &str, why: impl fmt::Display) -> HeroError {
    HeroError::File { path: path.into(), why: why.to_string() }
}

/// How many changes `paths` are to a person: a rename is one, though it is a file per language,
/// and so is a title, though it is two files.
pub fn edit_count<'a>(paths: impl Iterator<Item = &'a String>) -> usize {
    paths
        .map(|p| if p.starts_with(names::folder()) { names::folder() } else { p.strip_suffix("_localized.vsvg_c").or(p.strip_suffix(".vsvg_c")).unwrap_or(p) })
        .collect::<BTreeSet<_>>()
        .len()
}
