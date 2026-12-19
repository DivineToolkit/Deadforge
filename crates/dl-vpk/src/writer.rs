//! Write a VPK (v2, single `*_dir.vpk` with all file data embedded in it).
//!
//! This is the shape Deadlock loads as an addon (`game/citadel/addons/pakNN_dir.vpk`):
//! no numbered data archives, so a mod is one file to copy.

use std::collections::BTreeMap;
use std::path::Path;

use crate::{crc32, Result, VpkError, EMBEDDED_ARCHIVE, VPK_SIGNATURE};

const TERMINATOR: u16 = 0xFFFF;

/// Pack `files` (`/`-separated path inside the VPK, bytes) into `output`.
/// Later duplicates of a path replace earlier ones. The parent folder is created.
pub fn write_vpk(output: impl AsRef<Path>, files: &[(String, Vec<u8>)]) -> Result<()> {
    // ext -> dir -> name -> bytes
    let mut groups: BTreeMap<String, BTreeMap<String, BTreeMap<String, &[u8]>>> = BTreeMap::new();
    for (path, data) in files {
        let (dir, file) = split_path(path)?;
        let (name, ext) = match file.rsplit_once('.') {
            Some((n, e)) if !n.is_empty() => (n, e),
            _ => (file, ""),
        };
        let ext = if ext.is_empty() { " " } else { ext };
        let dir = if dir.is_empty() { " " } else { dir };
        groups.entry(ext.to_string()).or_default().entry(dir.to_string()).or_default().insert(name.to_string(), data.as_slice());
    }

    let mut tree: Vec<u8> = Vec::new();
    let mut data: Vec<u8> = Vec::new();
    let cstr = |t: &mut Vec<u8>, s: &str| {
        t.extend_from_slice(s.as_bytes());
        t.push(0);
    };
    for (ext, dirs) in &groups {
        cstr(&mut tree, ext);
        for (dir, names) in dirs {
            cstr(&mut tree, dir);
            for (name, bytes) in names {
                let offset = u32::try_from(data.len()).map_err(|_| VpkError::BadTree("VPK data over 4 GB"))?;
                let length = u32::try_from(bytes.len()).map_err(|_| VpkError::BadTree("file over 4 GB"))?;
                data.extend_from_slice(bytes);
                cstr(&mut tree, name);
                tree.extend_from_slice(&crc32(bytes).to_le_bytes());
                tree.extend_from_slice(&0u16.to_le_bytes()); // preload bytes
                tree.extend_from_slice(&EMBEDDED_ARCHIVE.to_le_bytes());
                tree.extend_from_slice(&offset.to_le_bytes());
                tree.extend_from_slice(&length.to_le_bytes());
                tree.extend_from_slice(&TERMINATOR.to_le_bytes());
            }
            tree.push(0); // end of names in this dir
        }
        tree.push(0); // end of dirs for this ext
    }
    tree.push(0); // end of exts

    let mut out = Vec::with_capacity(28 + tree.len() + data.len());
    out.extend_from_slice(&VPK_SIGNATURE.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(tree.len() as u32).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes()); // file data section
    out.extend_from_slice(&[0u8; 12]); // md5 / signature sections: none
    out.extend_from_slice(&tree);
    out.extend_from_slice(&data);

    let output = output.as_ref();
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(output, out)?;
    Ok(())
}

/// `a/b/c.ext` -> (`a/b`, `c.ext`). Rejects anything that could escape the VPK root.
fn split_path(path: &str) -> Result<(&str, &str)> {
    let bad =
        path.is_empty() || path.starts_with('/') || path.contains('\\') || path.contains(':') || path.split('/').any(|s| s.is_empty() || s == "." || s == "..");
    if bad {
        return Err(VpkError::BadTree("bad path inside VPK"));
    }
    Ok(path.rsplit_once('/').unwrap_or(("", path)))
}
