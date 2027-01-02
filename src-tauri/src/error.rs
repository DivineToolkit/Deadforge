//! The one error of commands: the text the page shows, what sort of failure it is, and what only the log gets.

use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering};

use serde::ser::SerializeStruct as _;
use serde::{Serialize, Serializer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Something the user chose or typed cannot be used.
    UserMistake,
    /// The app will not do it, and says why.
    Refused,
    /// There is nothing to do it with. The page may call that no failure.
    Empty,
    /// Something broke that the user could not help.
    Internal,
    Cancelled,
}

/// Reaches the page as its text alone; `Empty` with its kind and a job's with its number, which the page asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppError {
    text: String,
    kind: ErrorKind,
    cause: Option<String>,
    logged: bool,
    job: Option<u64>,
}

impl AppError {
    pub fn new(kind: ErrorKind, text: impl Into<String>) -> AppError {
        AppError { text: text.into(), kind, cause: None, logged: false, job: None }
    }

    pub fn user(text: impl Into<String>) -> AppError {
        AppError::new(ErrorKind::UserMistake, text)
    }

    pub fn refused(text: impl Into<String>) -> AppError {
        AppError::new(ErrorKind::Refused, text)
    }

    pub fn internal(text: impl Into<String>) -> AppError {
        AppError::new(ErrorKind::Internal, text)
    }

    pub fn cancelled() -> AppError {
        AppError::new(ErrorKind::Cancelled, "Cancelled.")
    }

    pub fn because(mut self, cause: impl fmt::Display) -> AppError {
        self.cause = Some(cause.to_string());
        self
    }

    /// The job it ended.
    pub fn of_job(mut self, id: u64) -> AppError {
        self.job = Some(id);
        self
    }

    /// The log has it already: it is not written a second time.
    pub fn already_logged(mut self) -> AppError {
        self.logged = true;
        self
    }

    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    pub fn cause(&self) -> Option<&str> {
        self.cause.as_deref()
    }
}

impl AppError {
    /// Writes it to the log under a reference of its own.
    pub fn log(&self) {
        if self.logged {
            return;
        }
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let (kind, cause) = (self.kind, self.cause.as_deref().unwrap_or(""));
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let reference = format!("{:08x}", crc32fast::hash(&time.to_le_bytes()) ^ NEXT.fetch_add(1, Ordering::Relaxed));
        match kind {
            ErrorKind::Internal => tracing::error!(?kind, reference, cause, "{}", self.text),
            ErrorKind::Cancelled => tracing::info!(?kind, reference, cause, "{}", self.text),
            ErrorKind::UserMistake | ErrorKind::Refused | ErrorKind::Empty => tracing::warn!(?kind, reference, cause, "{}", self.text),
        }
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl std::error::Error for AppError {}

impl Serialize for AppError {
    // A command's error is serialized once, on its way to the page: the one place that sees them all.
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.log();
        let empty = self.kind == ErrorKind::Empty;
        if !empty && self.job.is_none() {
            return s.serialize_str(&self.text);
        }
        let mut e = s.serialize_struct("AppError", 1 + usize::from(empty) + usize::from(self.job.is_some()))?;
        e.serialize_field("message", &self.text)?;
        if empty {
            e.serialize_field("kind", "empty")?;
        }
        if let Some(job) = self.job {
            e.serialize_field("job", &job)?;
        }
        e.end()
    }
}

/// A text the app wrote itself.
impl From<String> for AppError {
    fn from(text: String) -> AppError {
        AppError::refused(text)
    }
}

impl From<&str> for AppError {
    fn from(text: &str) -> AppError {
        AppError::refused(text)
    }
}

/// For a converted function called from one that still returns a text.
impl From<AppError> for String {
    fn from(e: AppError) -> String {
        e.text
    }
}

impl From<dl_addons::AddonsError> for AppError {
    fn from(e: dl_addons::AddonsError) -> AppError {
        use dl_addons::AddonsError as E;
        let kind = match &e {
            E::NotFound(_) | E::NotAPak(_) | E::NotMounted(_) => ErrorKind::UserMistake,
            E::Full | E::Refused(_) => ErrorKind::Refused,
            E::Folder(..) | E::Move { .. } => ErrorKind::Internal,
            E::Stopped => return AppError::cancelled(),
        };
        AppError::new(kind, e.to_string()).because(format_args!("{e:?}"))
    }
}

impl From<dl_workspace::PackError> for AppError {
    fn from(e: dl_workspace::PackError) -> AppError {
        use dl_workspace::PackError as E;
        let kind = match &e {
            E::Empty => ErrorKind::Empty,
            E::Name => ErrorKind::UserMistake,
            E::Write(_) | E::Open(_) | E::Check(_) | E::Missing { .. } => ErrorKind::Internal,
        };
        AppError::new(kind, e.to_string()).because(format_args!("{e:?}"))
    }
}

impl From<dl_preview::PreviewError> for AppError {
    fn from(e: dl_preview::PreviewError) -> AppError {
        use dl_preview::PreviewError as E;
        let kind = match &e {
            E::Picture(_) => ErrorKind::UserMistake,
            E::Refused(_) => ErrorKind::Refused,
            E::Decode(_) | E::Png(_) => ErrorKind::Internal,
        };
        AppError::new(kind, e.to_string())
    }
}

impl From<dl_preview::cache::CacheError> for AppError {
    fn from(e: dl_preview::cache::CacheError) -> AppError {
        use dl_preview::cache::CacheError as E;
        let kind = match &e {
            E::NoFolder | E::NoWriting(_) | E::NoRoom(..) => ErrorKind::UserMistake,
            E::Busy | E::Stopped => ErrorKind::Refused,
            E::Write(_) | E::Tidy(_) | E::File(..) | E::Io(_) | E::Json(_) | E::Left(_) => ErrorKind::Internal,
        };
        AppError::new(kind, e.to_string()).because(format_args!("{e:?}"))
    }
}

impl From<dl_voice::VoiceError> for AppError {
    fn from(e: dl_voice::VoiceError) -> AppError {
        AppError::refused(e.to_string())
    }
}

impl From<dl_effect_edit::Refusal> for AppError {
    fn from(e: dl_effect_edit::Refusal) -> AppError {
        let out = AppError::refused(e.said);
        match e.detail {
            Some(d) => out.because(d),
            None => out,
        }
    }
}

impl From<s2_vpk::VpkError> for AppError {
    fn from(e: s2_vpk::VpkError) -> AppError {
        AppError::refused(vpk_words(&e)).because(format_args!("{e:?}"))
    }
}

/// Said after a file that neither the mod nor the game holds.
pub const NOT_HELD: &str = "is not in the mod or in the game's files. Open the mod that has it, or pick another file.";

/// The file the open archives do not hold, when that is what `e` says.
pub fn not_held(e: &s2_vpk::VpkError) -> Option<String> {
    match e {
        s2_vpk::VpkError::Io(io) if io.kind() == std::io::ErrorKind::NotFound => io.to_string().strip_prefix("not in archive: ").map(str::to_owned),
        _ => None,
    }
}

/// `e` as a creator is told it.
pub fn vpk_words(e: &s2_vpk::VpkError) -> String {
    not_held(e).map_or_else(|| e.to_string(), |path| format!("{path} {NOT_HELD}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaches_the_page_as_the_same_text() {
        let e = AppError::from("no VPK open").because("the log's alone");
        assert_eq!(serde_json::to_string(&e).unwrap(), serde_json::to_string("no VPK open").unwrap());
        assert_eq!((e.to_string().as_str(), e.kind(), e.cause()), ("no VPK open", ErrorKind::Refused, Some("the log's alone")));
        assert_eq!(String::from(e), "no VPK open");
    }

    #[test]
    fn a_job_s_error_says_which_job() {
        let sent = |e: AppError| serde_json::to_value(e).unwrap();
        assert_eq!(sent(AppError::cancelled().of_job(7)), serde_json::json!({ "message": "Cancelled.", "job": 7 }));
        let empty = AppError::new(ErrorKind::Empty, "nothing").of_job(8);
        assert_eq!(sent(empty), serde_json::json!({ "message": "nothing", "kind": "empty", "job": 8 }));
    }

    #[test]
    fn typed_errors_keep_their_words() {
        use dl_preview::PreviewError;
        use dl_workspace::PackError;
        let of = |e: AppError| (e.to_string(), e.kind());
        assert_eq!(of(PackError::Empty.into()), (PackError::Empty.to_string(), ErrorKind::Empty));
        let sent = serde_json::to_value(AppError::from(PackError::Empty)).unwrap();
        assert_eq!(sent, serde_json::json!({ "message": PackError::Empty.to_string(), "kind": "empty" }));
        assert_eq!(of(PackError::Name.into()), ("bad file name".into(), ErrorKind::UserMistake));
        assert_eq!(of(PackError::Missing { held: 1, of: 2 }.into()), ("packed file holds 1 of 2 files".into(), ErrorKind::Internal));
        assert_eq!(of(PreviewError::Decode("x".into()).into()), ("decode failed: x".into(), ErrorKind::Internal));
        assert_eq!(of(PreviewError::Picture("x".into()).into()), ("Could not read this picture: x".into(), ErrorKind::UserMistake));
        assert_eq!(of(dl_voice::VoiceError("no voice".into()).into()), ("no voice".into(), ErrorKind::Refused));
        use dl_preview::cache::CacheError;
        assert_eq!(of(CacheError::Busy.into()), ("Another Deadforge window is already doing this".into(), ErrorKind::Refused));
        assert_eq!(of(CacheError::NoFolder.into()), ("That folder is not there.".into(), ErrorKind::UserMistake));
        let full = std::io::Error::other("full");
        assert_eq!(of(CacheError::Write(full).into()), ("The preload could not be written: full".into(), ErrorKind::Internal));
        let r = dl_effect_edit::Refusal { said: "Nothing was changed.".into(), detail: Some("m_x".into()), reopen: false };
        let e = AppError::from(r);
        assert_eq!((e.to_string().as_str(), e.cause()), ("Nothing was changed.", Some("m_x")));
    }
}
