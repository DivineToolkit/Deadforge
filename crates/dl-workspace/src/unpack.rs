//! Files out of an archive into a folder, all of them or none.

use std::fmt;
use std::path::{Path, PathBuf};

use s2_vpk::VpkError;

use crate::{left_behind, Scratch};

#[derive(Debug)]
pub enum UnpackError {
    /// An extract into `to` never ended; what it had taken out is in `left`.
    CutOff {
        to: PathBuf,
        left: Vec<PathBuf>,
    },
    Folder(PathBuf, std::io::Error),
    File(String, VpkError),
    Place(String),
}

impl fmt::Display for UnpackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UnpackError::CutOff { to, left } => {
                let left: Vec<_> = left.iter().map(|p| p.display().to_string()).collect();
                write!(
                    f,
                    "An earlier extract into {} was cut off, so some files there may be new and others old or missing. The files it had taken out are in {}. Copy back those you want, move or delete that folder, then extract again.",
                    to.display(),
                    left.join(", ")
                )
            }
            UnpackError::Folder(p, e) => write!(f, "{}: {e}", p.display()),
            UnpackError::File(p, e) => write!(f, "{p}: {e}"),
            UnpackError::Place(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for UnpackError {}

/// Extracts `files` into `to`, each with `one` (its number, the folder; it says where the file went). Until all are there
/// they are in a folder in `near`, on the same disk. `next` hears of each file before it (how many are done, of how many,
/// its path) and once more before they are placed; its error stops the work.
pub fn unpack<E: From<UnpackError>>(
    files: &[String],
    near: &Path,
    to: &Path,
    next: impl Fn(usize, usize, &str) -> Result<(), E>,
    one: impl Fn(usize, &Path) -> Result<PathBuf, VpkError>,
) -> Result<(), E> {
    if files.is_empty() {
        return Ok(());
    }
    let left = left_behind(to);
    if !left.is_empty() {
        return Err(UnpackError::CutOff { to: to.to_path_buf(), left }.into());
    }
    let scratch = Scratch::new(near).map_err(|e| UnpackError::Folder(near.to_path_buf(), e))?;
    let mut made = Vec::with_capacity(files.len());
    for (i, p) in files.iter().enumerate() {
        next(i, files.len(), p)?;
        let at = one(i, scratch.path()).map_err(|e| UnpackError::File(p.clone(), e))?;
        made.push(at.strip_prefix(scratch.path()).map_err(|e| UnpackError::Place(format!("{p}: {e}")))?.to_path_buf());
    }
    next(files.len(), files.len(), "")?;
    Ok(scratch.place(&made, to).map_err(UnpackError::Place)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::layers;

    #[derive(Debug)]
    enum Stop {
        Asked,
        Broke(UnpackError),
    }

    impl From<UnpackError> for Stop {
        fn from(e: UnpackError) -> Stop {
            Stop::Broke(e)
        }
    }

    #[test]
    fn a_stop_or_a_missing_file_leaves_the_folder_as_it_was() {
        let (d, l) = layers("unpack");
        let out = d.0.join("out");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("b.txt"), "there before").unwrap();
        let run = |files: &[&str], stop: usize| {
            let files: Vec<String> = files.iter().map(|f| f.to_string()).collect();
            unpack(&files, &out, &out, |done, _, _| if done == stop { Err(Stop::Asked) } else { Ok(()) }, |i, to| l.extract(&files[i], to))
        };
        let there = || std::fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>();
        for stop in 0..=2 {
            assert!(matches!(run(&["b.txt", "m/c.txt"], stop), Err(Stop::Asked)), "after {stop}");
        }
        match run(&["b.txt", "none.txt"], 9) {
            Err(Stop::Broke(e @ UnpackError::File(..))) => assert!(e.to_string().starts_with("none.txt: "), "{e}"),
            r => panic!("{r:?}"),
        }
        assert_eq!((there(), std::fs::read(out.join("b.txt")).unwrap()), (vec!["b.txt".into()], b"there before".to_vec()));

        run(&["b.txt", "m/c.txt"], 9).unwrap();
        assert_eq!(std::fs::read(out.join("b.txt")).unwrap(), b"mod b");
        assert_eq!(std::fs::read(out.join("m/c.txt")).unwrap(), b"game c");
        assert_eq!(there().len(), 2);
    }

    #[test]
    fn nothing_goes_into_a_folder_where_an_extract_was_cut_off() {
        let (d, l) = layers("unpack_cut");
        let left = d.0.join("deadforge-7-0.replaced");
        std::fs::create_dir(&left).unwrap();
        let files = ["b.txt".to_string()];
        let r: Result<(), Stop> = unpack(&files, &d.0, &d.0, |_, _, _| Ok(()), |i, to| l.extract(&files[i], to));
        match r {
            Err(Stop::Broke(e)) => assert!(e.to_string().contains("was cut off") && e.to_string().contains(&left.display().to_string()), "{e}"),
            r => panic!("{r:?}"),
        }
        assert!(!d.0.join("b.txt").exists());
    }
}
