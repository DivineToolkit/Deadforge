//! Changes to one particle effect file. A [`Session`] starts from a file's bytes and takes [`Op`]s in steps: a step is
//! made whole or refused with a [`Refusal`] a creator can read, and then nothing has changed. After each step the file
//! is written and read back, so what the session holds is what a save holds.

mod checks;
mod copy;
mod defaults;
mod ending;
mod field;
mod op;
mod parts;
mod places;
mod plain;
mod refusal;
mod replay;
mod session;
mod shapes;
mod stand_in;
mod starts;
mod view;

pub use checks::{NeedView, ProblemView, SnapshotView};
pub use copy::{draws, entry, Branch, CopyNeed, CopyPlan, Fix, Has, Host, PointFix};
pub use ending::{End, Way};
pub use field::{Bias, Choice, Curve, Field, FloatIn, Key, Map, Noise, Source, Stop, VecIn};
pub use op::{At, Change, On, Op, Original, PartData, Step, WholeFile};
pub use parts::NewPart;
pub use places::{Places, PlacesView, MOST_PLACES};
pub use plain::{plain_textures, PlainTexture};
pub use refusal::{field_name, part_name, Refusal};
pub use session::{same_effect, Bytes, Lost, Planned, Saved, Session, Starts, LEVELS};
pub use shapes::{shape, Shape};
pub use stand_in::{stand_in, GivenAs, Lasts, StandIn, StandInPoint};
pub use view::{code_point, ChildView, Doc, FieldView, ListView, PartView, PlaceView, PointView, Takes, ValueState};

/// The files beside the edited one, by compiled path: the open mod over the game.
pub trait Files {
    fn read(&self, path: &str) -> Option<Vec<u8>>;
    fn has(&self, path: &str) -> bool;
}

/// The compiled file's path from the name another file uses.
pub fn compiled(name: &str) -> String {
    format!("{}_c", name.trim_end_matches("_c").to_lowercase().replace('\\', "/"))
}

#[cfg(test)]
mod tests;
