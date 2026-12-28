//! One particle effect for the page: [`Effect::open`] says what it is made of and what the preview cannot run, and
//! [`Session`] simulates it on its own thread and answers with binary frames ([`packet`]).

mod body;
mod clips;
mod decal;
pub mod driving;
mod figure;
mod homes;
pub mod info;
mod look;
mod motion;
mod near;
mod open;
mod order;
pub mod packet;
mod paint;
mod points;
mod scene;
mod session;
mod settings;
mod sim;
mod texture;
mod tree;
mod units;

pub use body::Body;
pub use homes::home;
pub use info::{EffectInfo, JointInfo};
pub use look::Look;
pub use open::{Effect, Joint, Role};
pub use scene::Camera;
pub use session::{Change, Changed, Off, Placed, Session, Stop};
pub use sim::{Cast, Ending, Tables};
pub use texture::MOST_PIXELS;
pub use tree::{read_entries, tree, Entry, Index, Node};

/// Where an effect's files come from: the open mod over the game.
pub trait Files: Send + Sync {
    fn read(&self, path: &str) -> Result<Vec<u8>, String>;
    fn has(&self, path: &str) -> bool;
}

/// A compiled file's path from the name another file uses.
fn compiled(name: &str) -> String {
    format!("{}_c", name.trim_end_matches("_c"))
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod testutil;
