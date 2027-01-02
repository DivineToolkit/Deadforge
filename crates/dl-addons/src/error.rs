use std::path::PathBuf;

/// Why something was not done in addons, told to the creator.
#[derive(Debug)]
pub enum AddonsError {
    /// There is no mod with this library id.
    NotFound(String),
    NotAPak(String),
    /// The game does not load a file of this name.
    NotMounted(String),
    /// Every pak number is taken.
    Full,
    /// The creator stopped it.
    Stopped,
    Folder(PathBuf, std::io::Error),
    /// The files of the mod do not lie together, or whose they are can't be told.
    Refused(String),
    /// `file` could not be moved. Those that were moved before it are back, but for `stay`.
    Move {
        what: String,
        file: String,
        why: std::io::Error,
        stay: Vec<PathBuf>,
    },
}

impl std::fmt::Display for AddonsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AddonsError::NotFound(id) => write!(f, "{id}: not found in the addons folder"),
            AddonsError::NotAPak(name) => write!(f, "{name} is not a pak file"),
            AddonsError::NotMounted(name) => write!(f, "{name}: not a pakNN_dir.vpk the game mounts"),
            AddonsError::Full => f.write_str("no free pak number left"),
            AddonsError::Stopped => f.write_str("stopped"),
            AddonsError::Folder(dir, e) => write!(f, "{}: {e}", dir.display()),
            AddonsError::Refused(why) => f.write_str(why),
            AddonsError::Move { what, file, why, stay } => {
                write!(f, "{what}: Deadforge could not move {file}: {}. {}.", crate::moves::why(why), crate::told_back(stay))
            }
        }
    }
}

impl std::error::Error for AddonsError {}
