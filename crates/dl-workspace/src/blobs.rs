//! Blobs on disk, each named by its content.

use std::collections::BTreeSet;
use std::io::{self, Write};
use std::path::PathBuf;

use crate::Blob;

/// A folder of `<blake3 hex>.bin` files: equal bytes are stored once, and a name says what its
/// file must hold.
#[derive(Debug, Clone)]
pub struct BlobStore {
    dir: PathBuf,
}

impl BlobStore {
    /// The store in `dir`; nothing is read or made until it is used.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        BlobStore { dir: dir.into() }
    }

    /// The name `bytes` are stored under: their BLAKE3 hash, in lowercase hex.
    pub fn name(bytes: &[u8]) -> String {
        blake3::hash(bytes).to_hex().to_string()
    }

    /// Stores `bytes` unless their blob is there, and gives its name.
    pub fn put(&self, bytes: &[u8]) -> io::Result<String> {
        let name = Self::name(bytes);
        self.put_as(&name, bytes)?;
        Ok(name)
    }

    /// Stores `bytes` as `name`, which the caller knows is their name, unless that blob is there
    /// with their length. A new blob is written under a temporary name, flushed, then renamed, so a crash never
    /// leaves part of one under a name.
    pub fn put_as(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let path = self.path(name);
        if std::fs::metadata(&path).map_or(true, |m| !m.is_file() || m.len() != bytes.len() as u64) {
            let tmp = self.dir.join(format!("{name}.tmp"));
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(bytes)?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&tmp, &path)?;
        }
        Ok(())
    }

    /// The blob called `name`, checked against it.
    pub fn get(&self, name: &str) -> io::Result<Blob> {
        if name.len() != 64 || !name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{name:?} is not a blob name")));
        }
        let bytes = std::fs::read(self.path(name))?;
        if Self::name(&bytes) != name {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "the bytes do not match the name: the blob is damaged"));
        }
        Ok(bytes.into())
    }

    /// Removes every file but the blobs named in `keep`, and says how many went.
    pub fn keep_only(&self, keep: &BTreeSet<String>) -> io::Result<usize> {
        let mut gone = 0;
        for e in std::fs::read_dir(&self.dir)? {
            let p = e?.path();
            let kept = p.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".bin")).is_some_and(|n| keep.contains(n));
            if !kept && p.is_file() {
                std::fs::remove_file(&p)?;
                gone += 1;
            }
        }
        Ok(gone)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.bin"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("dl-workspace-blobs-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn files(d: &std::path::Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn equal_bytes_are_stored_once_under_their_hash() {
        let d = scratch("once");
        let s = BlobStore::new(&d);
        let a = s.put(b"abc").unwrap();
        assert_eq!(a, "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85");
        assert_eq!(BlobStore::name(b""), "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262");
        assert_eq!(s.put(b"abc").unwrap(), a);
        s.put_as(&a, b"abc").unwrap();
        assert_eq!(files(&d), [format!("{a}.bin")]);
        assert_eq!(&s.get(&a).unwrap()[..], b"abc");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_damaged_blob_or_a_foreign_name_is_refused() {
        let d = scratch("refused");
        let s = BlobStore::new(&d);
        let a = s.put(b"abc").unwrap();
        std::fs::write(d.join(format!("{a}.bin")), b"abd").unwrap();
        assert_eq!(s.get(&a).unwrap_err().kind(), io::ErrorKind::InvalidData);
        for bad in ["../x", "1", &a.to_uppercase()] {
            assert_eq!(s.get(bad).unwrap_err().kind(), io::ErrorKind::InvalidInput, "{bad}");
        }
        assert_eq!(s.get(&BlobStore::name(b"none")).unwrap_err().kind(), io::ErrorKind::NotFound);
        let _ = std::fs::remove_dir_all(&d);
    }

    fn rewritten_after_cut(tag: &str, cut: usize) {
        let d = scratch(tag);
        let s = BlobStore::new(&d);
        let a = s.put(b"abcdef").unwrap();
        std::fs::write(d.join(format!("{a}.bin")), &b"abcdef"[..cut]).unwrap();
        s.put_as(&a, b"abcdef").unwrap();
        assert_eq!(&s.get(&a).unwrap()[..], b"abcdef");
        assert_eq!(files(&d), [format!("{a}.bin")]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_truncated_blob_is_written_again() {
        rewritten_after_cut("cut", 3);
    }

    #[test]
    fn an_empty_blob_is_written_again() {
        rewritten_after_cut("empty", 0);
    }

    #[test]
    fn keep_only_removes_every_other_file() {
        let d = scratch("keep");
        let s = BlobStore::new(&d);
        let a = s.put(b"a").unwrap();
        let b = s.put(b"b").unwrap();
        std::fs::write(d.join("1.bin"), b"left by an older save").unwrap();
        std::fs::write(d.join(format!("{b}.tmp")), b"half").unwrap();
        assert_eq!(s.keep_only(&BTreeSet::from([a.clone()])).unwrap(), 3);
        assert_eq!(files(&d), [format!("{a}.bin")]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
