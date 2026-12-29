use std::fmt;

/// Why an effect could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum VfxError {
    /// The file is damaged or no particle file.
    Unread(String),
    /// The game would refuse the file, or what was made of it.
    Refused(String),
    /// What was asked for cannot be done with this effect.
    Choice(&'static str),
}

impl VfxError {
    pub(crate) fn unread(why: impl fmt::Display) -> VfxError {
        VfxError::Unread(why.to_string())
    }

    pub(crate) fn refused(why: impl fmt::Display) -> VfxError {
        VfxError::Refused(why.to_string())
    }
}

impl fmt::Display for VfxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VfxError::Unread(text) | VfxError::Refused(text) => f.write_str(text),
            VfxError::Choice(text) => f.write_str(text),
        }
    }
}

impl std::error::Error for VfxError {}

/// The app's commands answer with the text.
impl From<VfxError> for String {
    fn from(e: VfxError) -> Self {
        e.to_string()
    }
}
