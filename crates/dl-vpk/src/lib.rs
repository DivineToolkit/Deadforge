//! Reader for Valve VPK archives (versions 1 and 2).
//!
//! A VPK set is one `*_dir.vpk` file (header + file tree) plus numbered data
//! archives (`*_000.vpk`, `*_001.vpk`, ...). Small files may be embedded in the
//! dir file itself, and any file may carry a "preload" blob inside the tree.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

mod layers;
mod writer;
pub use writer::write_vpk;
pub use layers::{guess_game_vpk, Layers, LayeredListing, Origin};

pub const VPK_SIGNATURE: u32 = 0x55AA_1234;
/// `archive_index` value meaning "data lives in the dir file after the tree".
pub const EMBEDDED_ARCHIVE: u16 = 0x7FFF;
const ENTRY_TERMINATOR: u16 = 0xFFFF;

#[derive(Debug)]
pub enum VpkError {
    Io(io::Error),
    BadSignature(u32),
    UnsupportedVersion(u32),
    Truncated,
    BadTree(&'static str),
    BadDirName(PathBuf),
    MissingArchive(PathBuf),
    CrcMismatch { path: String, expected: u32, actual: u32 },
}

impl fmt::Display for VpkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VpkError::Io(e) => write!(f, "io error: {e}"),
            VpkError::BadSignature(s) => write!(f, "not a VPK file (signature {s:#010x})"),
            VpkError::UnsupportedVersion(v) => write!(f, "unsupported VPK version {v}"),
            VpkError::Truncated => write!(f, "VPK file is truncated"),
            VpkError::BadTree(why) => write!(f, "corrupt VPK tree: {why}"),
            VpkError::BadDirName(p) => {
                write!(f, "dir file must be named *_dir.vpk: {}", p.display())
            }
            VpkError::MissingArchive(p) => write!(f, "data archive not found: {}", p.display()),
            VpkError::CrcMismatch { path, expected, actual } => write!(
                f,
                "crc mismatch for {path}: expected {expected:#010x}, got {actual:#010x}"
            ),
        }
    }
}

impl std::error::Error for VpkError {}

impl From<io::Error> for VpkError {
    fn from(e: io::Error) -> Self {
        VpkError::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, VpkError>;

#[derive(Debug, Clone)]
pub struct VpkEntry {
    /// Full path inside the archive, `/`-separated, e.g. `sounds/vo/abrams/hello.vsnd_c`.
    pub path: String,
    pub crc: u32,
    pub archive_index: u16,
    /// Offset inside the data archive (or embedded data block).
    pub offset: u32,
    /// Bytes stored in the data archive (excludes preload).
    pub length: u32,
    /// Bytes stored directly in the tree.
    pub preload: Vec<u8>,
}

impl VpkEntry {
    /// Total file size in bytes.
    pub fn size(&self) -> u64 {
        self.preload.len() as u64 + self.length as u64
    }

    pub fn extension(&self) -> &str {
        self.path.rsplit_once('.').map(|(_, e)| e).unwrap_or("")
    }

    /// Relative path that is safe to join onto an output directory.
    /// Returns `None` if the entry path would escape it (`..`, absolute, drive prefix).
    pub fn safe_relative_path(&self) -> Option<PathBuf> {
        let mut out = PathBuf::new();
        for comp in Path::new(&self.path).components() {
            match comp {
                Component::Normal(c) => out.push(c),
                _ => return None,
            }
        }
        if out.as_os_str().is_empty() {
            None
        } else {
            Some(out)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderInfo {
    pub name: String,
    /// Number of files below this folder, counting subfolders.
    pub file_count: usize,
}

/// One level of the archive's folder tree.
#[derive(Debug)]
pub struct DirListing<'a> {
    pub folders: Vec<FolderInfo>,
    pub files: Vec<&'a VpkEntry>,
}

#[derive(Debug)]
pub struct VpkArchive {
    dir_path: PathBuf,
    /// The dir file, kept open: it can be renamed or moved (a mod turned off) and still be read.
    file: std::sync::Mutex<File>,
    version: u32,
    /// Where embedded data starts inside the dir file (header + tree).
    data_offset: u64,
    entries: Vec<VpkEntry>,
    /// path -> index into `entries`, so `get` is O(1) on archives with 100k+ files.
    index: HashMap<String, usize>,
}

impl VpkArchive {
    /// Open a `*_dir.vpk` file and parse its tree. File data is read lazily.
    pub fn open(dir_path: impl AsRef<Path>) -> Result<Self> {
        let dir_path = dir_path.as_ref().to_path_buf();
        let mut f = File::open(&dir_path)?;

        let mut head = [0u8; 12];
        read_exact_or_truncated(&mut f, &mut head)?;
        let sig = u32::from_le_bytes(head[0..4].try_into().unwrap());
        if sig != VPK_SIGNATURE {
            return Err(VpkError::BadSignature(sig));
        }
        let version = u32::from_le_bytes(head[4..8].try_into().unwrap());
        let tree_size = u32::from_le_bytes(head[8..12].try_into().unwrap()) as u64;

        let header_size: u64 = match version {
            1 => 12,
            2 => {
                // 4 extra u32 fields we do not need, but must skip.
                let mut extra = [0u8; 16];
                read_exact_or_truncated(&mut f, &mut extra)?;
                28
            }
            v => return Err(VpkError::UnsupportedVersion(v)),
        };

        let mut tree = vec![0u8; tree_size as usize];
        read_exact_or_truncated(&mut f, &mut tree)?;
        let entries = parse_tree(&tree)?;

        let mut index = HashMap::with_capacity(entries.len());
        for (i, e) in entries.iter().enumerate() {
            index.entry(e.path.clone()).or_insert(i);
        }

        Ok(Self {
            dir_path,
            file: std::sync::Mutex::new(f),
            version,
            data_offset: header_size + tree_size,
            entries,
            index,
        })
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn dir_path(&self) -> &Path {
        &self.dir_path
    }

    pub fn entries(&self) -> &[VpkEntry] {
        &self.entries
    }

    pub fn get(&self, path: &str) -> Option<&VpkEntry> {
        self.index.get(path).map(|&i| &self.entries[i])
    }

    /// Case-insensitive substring search over entry paths.
    pub fn search<'a>(&'a self, query: &str) -> impl Iterator<Item = &'a VpkEntry> + 'a {
        let q = query.to_lowercase();
        self.entries
            .iter()
            .filter(move |e| q.is_empty() || e.path.to_lowercase().contains(&q))
    }

    /// List one folder level. `dir` is `""` for the root, else e.g. `"sounds/vo"`
    /// (leading/trailing `/` tolerated). Folders carry a recursive file count.
    pub fn read_dir(&self, dir: &str) -> DirListing<'_> {
        let dir = dir.trim_matches('/');
        let prefix = if dir.is_empty() { String::new() } else { format!("{dir}/") };
        let mut folders: BTreeMap<&str, usize> = BTreeMap::new();
        let mut files: Vec<&VpkEntry> = Vec::new();
        for e in &self.entries {
            let Some(rest) = e.path.strip_prefix(prefix.as_str()) else { continue };
            match rest.split_once('/') {
                Some((name, _)) => *folders.entry(name).or_insert(0) += 1,
                None => files.push(e),
            }
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        DirListing {
            folders: folders
                .into_iter()
                .map(|(name, file_count)| FolderInfo { name: name.to_string(), file_count })
                .collect(),
            files,
        }
    }

    /// Path of numbered data archive `index`, derived from the dir file name.
    pub fn archive_path(&self, index: u16) -> Result<PathBuf> {
        let name = self
            .dir_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| VpkError::BadDirName(self.dir_path.clone()))?;
        let stem = name
            .strip_suffix("_dir.vpk")
            .ok_or_else(|| VpkError::BadDirName(self.dir_path.clone()))?;
        Ok(self.dir_path.with_file_name(format!("{stem}_{index:03}.vpk")))
    }

    /// Read a whole file (preload + archive data) into memory.
    pub fn read(&self, entry: &VpkEntry) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(entry.size() as usize);
        out.extend_from_slice(&entry.preload);
        if entry.length > 0 {
            if entry.archive_index == EMBEDDED_ARCHIVE {
                let mut f = self.file.lock().unwrap_or_else(|e| e.into_inner());
                f.seek(SeekFrom::Start(self.data_offset + entry.offset as u64))?;
                let start = out.len();
                out.resize(start + entry.length as usize, 0);
                read_exact_or_truncated(&mut *f, &mut out[start..])?;
                return Ok(out);
            }
            let path = self.archive_path(entry.archive_index)?;
            let mut f = File::open(&path).map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    VpkError::MissingArchive(path.clone())
                } else {
                    VpkError::Io(e)
                }
            })?;
            f.seek(SeekFrom::Start(entry.offset as u64))?;
            let start = out.len();
            out.resize(start + entry.length as usize, 0);
            read_exact_or_truncated(&mut f, &mut out[start..])?;
        }
        Ok(out)
    }

    /// Like [`read`](Self::read) but also checks the stored CRC32.
    pub fn read_verified(&self, entry: &VpkEntry) -> Result<Vec<u8>> {
        let data = self.read(entry)?;
        let actual = crc32(&data);
        if actual != entry.crc {
            return Err(VpkError::CrcMismatch {
                path: entry.path.clone(),
                expected: entry.crc,
                actual,
            });
        }
        Ok(data)
    }

    /// Extract one entry under `out_dir`, keeping its folder structure.
    /// Returns the written path. Refuses paths that would escape `out_dir`.
    pub fn extract(&self, entry: &VpkEntry, out_dir: impl AsRef<Path>) -> Result<PathBuf> {
        let rel = entry
            .safe_relative_path()
            .ok_or(VpkError::BadTree("entry path escapes output directory"))?;
        let dest = out_dir.as_ref().join(rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&dest, self.read(entry)?)?;
        Ok(dest)
    }
}

fn read_exact_or_truncated(r: &mut impl Read, buf: &mut [u8]) -> Result<()> {
    r.read_exact(buf).map_err(|e| {
        if e.kind() == io::ErrorKind::UnexpectedEof {
            VpkError::Truncated
        } else {
            VpkError::Io(e)
        }
    })
}

struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or(VpkError::Truncated)?;
        let s = self.buf.get(self.pos..end).ok_or(VpkError::Truncated)?;
        self.pos = end;
        Ok(s)
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn cstr(&mut self) -> Result<&'a str> {
        let rest = &self.buf[self.pos.min(self.buf.len())..];
        let len = rest
            .iter()
            .position(|&b| b == 0)
            .ok_or(VpkError::BadTree("unterminated string"))?;
        let s = std::str::from_utf8(&rest[..len])
            .map_err(|_| VpkError::BadTree("non-utf8 string"))?;
        self.pos += len + 1;
        Ok(s)
    }
}

fn parse_tree(tree: &[u8]) -> Result<Vec<VpkEntry>> {
    let mut c = Cursor { buf: tree, pos: 0 };
    let mut entries = Vec::new();

    loop {
        let ext = c.cstr()?;
        if ext.is_empty() {
            break;
        }
        loop {
            let dir = c.cstr()?;
            if dir.is_empty() {
                break;
            }
            loop {
                let name = c.cstr()?;
                if name.is_empty() {
                    break;
                }
                let crc = c.u32()?;
                let preload_len = c.u16()? as usize;
                let archive_index = c.u16()?;
                let offset = c.u32()?;
                let length = c.u32()?;
                if c.u16()? != ENTRY_TERMINATOR {
                    return Err(VpkError::BadTree("bad entry terminator"));
                }
                let preload = c.take(preload_len)?.to_vec();

                let ext = if ext == " " { "" } else { ext };
                let dir = if dir == " " { "" } else { dir };
                let mut path = String::new();
                if !dir.is_empty() {
                    path.push_str(dir);
                    path.push('/');
                }
                path.push_str(name);
                if !ext.is_empty() {
                    path.push('.');
                    path.push_str(ext);
                }
                entries.push(VpkEntry { path, crc, archive_index, offset, length, preload });
            }
        }
    }
    Ok(entries)
}

/// CRC-32 (IEEE), the checksum VPK stores per file.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    enum Loc {
        Embedded,
        Archive(u16),
    }

    struct TestFile {
        path: &'static str,
        data: Vec<u8>,
        loc: Loc,
        preload: usize,
    }

    fn tmp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("dl-vpk-test-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Build a v2 VPK set named `pak01_dir.vpk` (+ `pak01_000.vpk`) inside `dir`.
    fn build(dir: &Path, files: &[TestFile], version: u32) -> PathBuf {
        let mut embedded = Vec::new();
        let mut archive0 = Vec::new();
        // ext -> dir -> [(name, entry bytes, preload)]
        let mut groups: BTreeMap<String, BTreeMap<String, Vec<(String, Vec<u8>)>>> = BTreeMap::new();

        for f in files {
            let (stem, ext) = f.path.rsplit_once('.').unwrap_or((f.path, ""));
            let (d, name) = stem.rsplit_once('/').unwrap_or(("", stem));
            let ext = if ext.is_empty() { " ".to_string() } else { ext.to_string() };
            let d = if d.is_empty() { " ".to_string() } else { d.to_string() };

            let preload = &f.data[..f.preload];
            let rest = &f.data[f.preload..];
            let (idx, offset) = match f.loc {
                Loc::Embedded => (EMBEDDED_ARCHIVE, embedded.len()),
                Loc::Archive(i) => {
                    assert_eq!(i, 0);
                    (i, archive0.len())
                }
            };
            match f.loc {
                Loc::Embedded => embedded.extend_from_slice(rest),
                Loc::Archive(_) => archive0.extend_from_slice(rest),
            }

            let mut e = Vec::new();
            e.extend_from_slice(&crc32(&f.data).to_le_bytes());
            e.extend_from_slice(&(preload.len() as u16).to_le_bytes());
            e.extend_from_slice(&idx.to_le_bytes());
            e.extend_from_slice(&(offset as u32).to_le_bytes());
            e.extend_from_slice(&(rest.len() as u32).to_le_bytes());
            e.extend_from_slice(&ENTRY_TERMINATOR.to_le_bytes());
            e.extend_from_slice(preload);
            groups.entry(ext).or_default().entry(d).or_default().push((name.to_string(), e));
        }

        let mut tree = Vec::new();
        let cs = |t: &mut Vec<u8>, s: &str| {
            t.extend_from_slice(s.as_bytes());
            t.push(0);
        };
        for (ext, dirs) in &groups {
            cs(&mut tree, ext);
            for (d, names) in dirs {
                cs(&mut tree, d);
                for (name, e) in names {
                    cs(&mut tree, name);
                    tree.extend_from_slice(e);
                }
                tree.push(0);
            }
            tree.push(0);
        }
        tree.push(0);

        let mut out = Vec::new();
        out.extend_from_slice(&VPK_SIGNATURE.to_le_bytes());
        out.extend_from_slice(&version.to_le_bytes());
        out.extend_from_slice(&(tree.len() as u32).to_le_bytes());
        if version == 2 {
            out.extend_from_slice(&(embedded.len() as u32).to_le_bytes());
            out.extend_from_slice(&[0u8; 12]);
        }
        out.extend_from_slice(&tree);
        out.extend_from_slice(&embedded);

        let dir_path = dir.join("pak01_dir.vpk");
        std::fs::write(&dir_path, out).unwrap();
        if !archive0.is_empty() {
            std::fs::write(dir.join("pak01_000.vpk"), archive0).unwrap();
        }
        dir_path
    }

    fn sample() -> Vec<TestFile> {
        vec![
            TestFile { path: "sounds/vo/abrams/hello.vsnd_c", data: b"HELLO-AUDIO".to_vec(), loc: Loc::Archive(0), preload: 0 },
            TestFile { path: "sounds/vo/abrams/bye.vsnd_c", data: b"BYE-AUDIO!!".to_vec(), loc: Loc::Embedded, preload: 0 },
            TestFile { path: "particles/ult.vpcf_c", data: b"PRELOADbody".to_vec(), loc: Loc::Archive(0), preload: 7 },
            TestFile { path: "readme", data: b"no extension".to_vec(), loc: Loc::Embedded, preload: 0 },
        ]
    }

    #[test]
    fn crc32_known_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn lists_and_reads_every_storage_kind() {
        let dir = tmp_dir("read");
        let vpk = VpkArchive::open(build(&dir, &sample(), 2)).unwrap();
        assert_eq!(vpk.version(), 2);
        assert_eq!(vpk.entries().len(), 4);

        for f in sample() {
            let e = vpk.get(f.path).unwrap_or_else(|| panic!("missing {}", f.path));
            assert_eq!(e.size() as usize, f.data.len(), "{}", f.path);
            assert_eq!(vpk.read_verified(e).unwrap(), f.data, "{}", f.path);
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn reads_v1_header() {
        let dir = tmp_dir("v1");
        let vpk = VpkArchive::open(build(&dir, &sample(), 1)).unwrap();
        assert_eq!(vpk.version(), 1);
        let e = vpk.get("sounds/vo/abrams/bye.vsnd_c").unwrap();
        assert_eq!(vpk.read(e).unwrap(), b"BYE-AUDIO!!");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn search_is_case_insensitive() {
        let dir = tmp_dir("search");
        let vpk = VpkArchive::open(build(&dir, &sample(), 2)).unwrap();
        let hits: Vec<_> = vpk.search("ABRAMS").map(|e| e.path.as_str()).collect();
        assert_eq!(hits.len(), 2);
        assert_eq!(vpk.search("").count(), 4);
        assert_eq!(vpk.search("vpcf").count(), 1);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn read_dir_lists_one_level() {
        let dir = tmp_dir("readdir");
        let vpk = VpkArchive::open(build(&dir, &sample(), 2)).unwrap();

        let root = vpk.read_dir("");
        assert_eq!(
            root.folders,
            vec![
                FolderInfo { name: "particles".into(), file_count: 1 },
                FolderInfo { name: "sounds".into(), file_count: 2 },
            ]
        );
        assert_eq!(root.files.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(), ["readme"]);

        let vo = vpk.read_dir("sounds/vo/");
        assert_eq!(vo.folders, vec![FolderInfo { name: "abrams".into(), file_count: 2 }]);
        assert!(vo.files.is_empty());

        let abrams = vpk.read_dir("/sounds/vo/abrams");
        assert!(abrams.folders.is_empty());
        assert_eq!(
            abrams.files.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(),
            ["sounds/vo/abrams/bye.vsnd_c", "sounds/vo/abrams/hello.vsnd_c"]
        );

        // a folder name that is only a prefix of another must not match
        assert!(vpk.read_dir("sound").folders.is_empty());
        assert!(vpk.read_dir("nope").files.is_empty());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn extract_keeps_folders() {
        let dir = tmp_dir("extract");
        let vpk = VpkArchive::open(build(&dir, &sample(), 2)).unwrap();
        let out = dir.join("out");
        let e = vpk.get("sounds/vo/abrams/hello.vsnd_c").unwrap();
        let written = vpk.extract(e, &out).unwrap();
        assert_eq!(written, out.join("sounds/vo/abrams/hello.vsnd_c"));
        assert_eq!(std::fs::read(written).unwrap(), b"HELLO-AUDIO");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn rejects_path_traversal() {
        for bad in ["../evil.txt", "/abs/evil.txt", "a/../../evil.txt", ""] {
            let e = VpkEntry { path: bad.into(), crc: 0, archive_index: 0, offset: 0, length: 0, preload: vec![] };
            assert!(e.safe_relative_path().is_none(), "{bad:?} should be rejected");
        }
        let ok = VpkEntry { path: "a/b.txt".into(), crc: 0, archive_index: 0, offset: 0, length: 0, preload: vec![] };
        assert_eq!(ok.safe_relative_path().unwrap(), PathBuf::from("a/b.txt"));
    }

    #[test]
    fn detects_corruption_and_bad_input() {
        let dir = tmp_dir("bad");
        let dir_path = build(&dir, &sample(), 2);

        // flip a byte in the data archive -> CRC mismatch
        let pak = dir.join("pak01_000.vpk");
        let mut bytes = std::fs::read(&pak).unwrap();
        bytes[0] ^= 0xFF;
        std::fs::write(&pak, bytes).unwrap();
        let vpk = VpkArchive::open(&dir_path).unwrap();
        let e = vpk.get("sounds/vo/abrams/hello.vsnd_c").unwrap();
        assert!(matches!(vpk.read_verified(e), Err(VpkError::CrcMismatch { .. })));

        // missing archive
        std::fs::remove_file(&pak).unwrap();
        assert!(matches!(vpk.read(e), Err(VpkError::MissingArchive(_))));

        // not a vpk
        let junk = dir.join("junk_dir.vpk");
        std::fs::write(&junk, [0u8; 64]).unwrap();
        assert!(matches!(VpkArchive::open(&junk), Err(VpkError::BadSignature(0))));

        // truncated tree
        let full = std::fs::read(&dir_path).unwrap();
        let cut = dir.join("cut_dir.vpk");
        std::fs::write(&cut, &full[..40]).unwrap();
        assert!(matches!(VpkArchive::open(&cut), Err(VpkError::Truncated)));
        std::fs::remove_dir_all(dir).ok();
    }

    fn tf(path: &'static str, data: &[u8]) -> TestFile {
        TestFile { path, data: data.to_vec(), loc: Loc::Embedded, preload: 0 }
    }

    /// game: model + 2 voice files + a particle; mod: swapped model + one edited voice file.
    fn layered(tag: &str) -> (Layers, PathBuf, PathBuf) {
        let root = tmp_dir(tag);
        let (gd, md) = (root.join("game"), root.join("mod"));
        std::fs::create_dir_all(&gd).unwrap();
        std::fs::create_dir_all(&md).unwrap();
        let g = build(&gd, &[
            tf("models/hero.vmdl_c", b"GAME-MODEL"),
            tf("sounds/vo/a.vsnd_c", b"GAME-A"),
            tf("sounds/vo/b.vsnd_c", b"GAME-B"),
            tf("particles/p.vpcf_c", b"GAME-P"),
        ], 2);
        let m = build(&md, &[
            tf("models/hero.vmdl_c", b"MOD-MODEL"),
            tf("sounds/vo/a.vsnd_c", b"MOD-A"),
        ], 2);
        (Layers::new(VpkArchive::open(&m).unwrap(), Some(VpkArchive::open(&g).unwrap())), root, g)
    }

    #[test]
    fn pack_omits_defaults_and_preserves_new_paths() {
        let (layers, root, game) = layered("mod-pack");
        let edits = std::collections::BTreeMap::from([
            ("models/hero.vmdl_c".into(), b"GAME-MODEL".to_vec()),
            ("sounds/vo/b.vsnd_c".into(), b"GAME-B".to_vec()),
            ("particles/p.vpcf_c".into(), b"EDIT-P".to_vec()),
            ("custom/copy.vsnd_c".into(), b"GAME-B".to_vec()),
        ]);
        let (files, count) = layers.mod_files(edits.clone(), false).unwrap();
        assert_eq!((files.len(), count), (3, 2));
        let out = root.join("output_dir.vpk");
        write_vpk(&out, &files).unwrap();
        let packed = VpkArchive::open(out).unwrap();
        assert!(packed.get("models/hero.vmdl_c").is_none());
        assert!(packed.get("sounds/vo/b.vsnd_c").is_none());
        let installed = Layers::new(packed, Some(VpkArchive::open(game).unwrap()));
        assert_eq!(installed.read("models/hero.vmdl_c").unwrap(), b"GAME-MODEL");
        assert_eq!(installed.read("sounds/vo/a.vsnd_c").unwrap(), b"MOD-A");
        assert_eq!(installed.read("particles/p.vpcf_c").unwrap(), b"EDIT-P");
        assert_eq!(installed.read("custom/copy.vsnd_c").unwrap(), b"GAME-B");
        let (patch, count) = layers.mod_files(edits, true).unwrap();
        assert_eq!((patch.len(), count), (2, 2));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn pack_skips_stock_copies_and_never_bundles_the_open_game() {
        let root = tmp_dir("pack-defaults");
        let dir = root.join("citadel");
        let addons = dir.join("addons");
        std::fs::create_dir_all(&addons).unwrap();
        let stock = build(&dir, &[tf("ui/a.vtex_c", b"AAA"), tf("ui/b.vtex_c", b"BBB")], 2);
        let addon = build(&addons, &[tf("ui/a.vtex_c", b"AAA"), tf("ui/b.vtex_c", b"XYZ")], 2);
        let game = Layers::new(VpkArchive::open(&stock).unwrap(), None);
        assert!(game.mod_files(Default::default(), false).unwrap().0.is_empty());
        let layers = Layers::new(VpkArchive::open(&addon).unwrap(), Some(VpkArchive::open(stock).unwrap()));
        let (files, count) = layers.mod_files(Default::default(), false).unwrap();
        assert_eq!(files, vec![("ui/b.vtex_c".to_owned(), b"XYZ".to_vec())]);
        assert_eq!(count, 0);
        let standalone = layers.with_base(None);
        assert_eq!(standalone.mod_files(Default::default(), false).unwrap().0.len(), 2);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn pack_callback_sees_only_changed_files_the_game_also_has() {
        let (layers, root, _) = layered("mod-callback");
        let edits = std::collections::BTreeMap::from([
            ("sounds/vo/b.vsnd_c".into(), b"GAME-B".to_vec()), // a byte copy: no need to ask
            ("particles/p.vpcf_c".into(), b"EDIT-P".to_vec()),
            ("custom/new.vsnd_c".into(), b"NEW".to_vec()),
        ]);
        let asked = std::cell::RefCell::new(Vec::new());
        let (files, count) = layers
            .mod_files_with(edits, false, |_, entry, data, edited| {
                asked.borrow_mut().push((entry.path.clone(), data.to_vec(), edited));
                !edited && entry.path.starts_with("sounds/vo/")
            })
            .unwrap();
        let mut asked = asked.into_inner();
        asked.sort();
        assert_eq!(asked, vec![
            ("models/hero.vmdl_c".to_owned(), b"MOD-MODEL".to_vec(), false),
            ("particles/p.vpcf_c".to_owned(), b"EDIT-P".to_vec(), true),
            ("sounds/vo/a.vsnd_c".to_owned(), b"MOD-A".to_vec(), false),
        ]);
        let mut paths: Vec<_> = files.iter().map(|f| f.0.as_str()).collect();
        paths.sort();
        assert_eq!((paths, count), (vec!["custom/new.vsnd_c", "models/hero.vmdl_c", "particles/p.vpcf_c"], 2));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn layers_mod_wins_and_game_fills_gaps() {
        let (l, root, _) = layered("layers-get");
        assert_eq!(l.read("models/hero.vmdl_c").unwrap(), b"MOD-MODEL");
        assert_eq!(l.read("sounds/vo/a.vsnd_c").unwrap(), b"MOD-A");
        assert_eq!(l.read("sounds/vo/b.vsnd_c").unwrap(), b"GAME-B");
        assert_eq!(l.read("particles/p.vpcf_c").unwrap(), b"GAME-P");
        assert_eq!(l.origin("sounds/vo/b.vsnd_c"), Some(Origin::Game));
        assert_eq!(l.origin("sounds/vo/a.vsnd_c"), Some(Origin::Mod));
        assert!(l.read("nope.txt").is_err());
        assert_eq!(l.total(), 4); // 2 mod + 2 game-only
        assert_eq!(l.counts(), (2, 2));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn layers_entries_search_and_dirs_merge() {
        let (l, root, _) = layered("layers-merge");
        assert_eq!(l.entries().count(), 4);
        let vo: Vec<_> = l.search("VO/").map(|(o, e)| (o, e.path.clone())).collect();
        assert_eq!(vo.len(), 2);
        let top = l.read_dir("");
        let names: Vec<_> = top.folders.iter().map(|f| (f.name.as_str(), f.file_count)).collect();
        assert_eq!(names, vec![("models", 1), ("particles", 1), ("sounds", 2)]);
        let vo = l.read_dir("sounds/vo");
        let rows: Vec<_> = vo.files.iter().map(|(o, e)| (*o, e.path.as_str())).collect();
        assert_eq!(rows, vec![
            (Origin::Mod, "sounds/vo/a.vsnd_c"),
            (Origin::Game, "sounds/vo/b.vsnd_c"),
        ]);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn layers_extract_and_without_base() {
        let (l, root, g) = layered("layers-extract");
        let out = root.join("out");
        let p = l.extract("particles/p.vpcf_c", &out).unwrap();
        assert_eq!(std::fs::read(p).unwrap(), b"GAME-P");
        // dropping the game layer leaves only the mod's files
        let l = l.with_base(None);
        assert!(!l.has_base());
        assert_eq!(l.total(), 2);
        assert!(l.read("particles/p.vpcf_c").is_err());
        // and it can be put back
        let l = l.with_base(Some(VpkArchive::open(&g).unwrap()));
        assert_eq!(l.total(), 4);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn guess_finds_game_vpk_above_a_mod() {
        let root = tmp_dir("guess");
        let citadel = root.join("citadel");
        let addons = citadel.join("addons").join("mymod");
        std::fs::create_dir_all(&addons).unwrap();
        let game = build(&citadel, &[tf("a.txt", b"x")], 2);
        let modv = build(&addons, &[tf("b.txt", b"y")], 2);
        assert_eq!(guess_game_vpk(&modv).unwrap().canonicalize().unwrap(), game.canonicalize().unwrap());
        // the game VPK itself has nothing above it to fall back to
        assert!(guess_game_vpk(&game).map_or(true, |p| p.canonicalize().unwrap() != game.canonicalize().unwrap()));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn writer_round_trips_through_reader() {
        let dir = tmp_dir("writer");
        let out = dir.join("addons").join("pak99_dir.vpk");
        let files = vec![
            ("sounds/vo/a/hello.vsnd_c".to_string(), b"HELLO".to_vec()),
            ("sounds/vo/a/bye.vsnd_c".to_string(), vec![7u8; 5000]),
            ("noext".to_string(), b"X".to_vec()),
            ("top.txt".to_string(), Vec::new()),
            ("sounds/vo/a/hello.vsnd_c".to_string(), b"HELLO2".to_vec()), // duplicate: last wins
        ];
        write_vpk(&out, &files).unwrap();
        let v = VpkArchive::open(&out).unwrap();
        assert_eq!(v.entries().len(), 4);
        for (p, d) in [("sounds/vo/a/hello.vsnd_c", &b"HELLO2"[..]), ("noext", b"X"), ("top.txt", b""), ("sounds/vo/a/bye.vsnd_c", &[7u8; 5000][..])] {
            let e = v.get(p).unwrap_or_else(|| panic!("missing {p}"));
            assert_eq!(v.read_verified(e).unwrap(), d, "{p}");
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn open_file_survives_being_moved_and_replaced() {
        let dir = std::env::temp_dir().join(format!("dl-vpk-move-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b, c) = (dir.join("pak01_dir.vpk"), dir.join("pak02_dir.vpk"), dir.join("new_dir.vpk"));
        write_vpk(&a, &[("x/a.txt".into(), b"one".to_vec())]).unwrap();
        let v = VpkArchive::open(&a).unwrap();
        std::fs::rename(&a, &b).unwrap();
        assert_eq!(v.read(v.get("x/a.txt").unwrap()).unwrap(), b"one");
        // Packing over the opened file still works.
        write_vpk(&c, &[("x/a.txt".into(), b"two".to_vec())]).unwrap();
        std::fs::rename(&c, &b).unwrap();
        assert_eq!(v.read(v.get("x/a.txt").unwrap()).unwrap(), b"one");
        let n = VpkArchive::open(&b).unwrap();
        assert_eq!(n.read(n.get("x/a.txt").unwrap()).unwrap(), b"two");
        drop((v, n));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn writer_rejects_escaping_paths() {
        let dir = tmp_dir("writer-bad");
        let out = dir.join("x_dir.vpk");
        for bad in ["../x.txt", "/abs.txt", "a//b.txt", "a\\b.txt", "C:/x.txt", ""] {
            assert!(write_vpk(&out, &[(bad.to_string(), vec![1])]).is_err(), "{bad}");
        }
        std::fs::remove_dir_all(dir).ok();
    }
}
