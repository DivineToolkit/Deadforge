//! A mod in a `.zip`, as the export makes it: its `.vpk` files are unpacked to the app's folder and opened there.

use std::path::{Path, PathBuf};

/// The most one unpacked file may take: a VPK's offsets are 32 bit.
const MOST: u64 = u32::MAX as u64;

struct Entry {
    name: String,
    method: u16,
    flags: u16,
    crc: u32,
    packed: u32,
    size: u32,
    at: u32,
}

fn u16_at(z: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(z.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(z: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(z.get(at..at + 4)?.try_into().ok()?))
}

const DAMAGED: &str = "the zip is damaged or cut off";

fn entries(z: &[u8]) -> Result<Vec<Entry>, String> {
    // The end record sits before a comment of at most 64 KB.
    let end = (0..=z.len().saturating_sub(22))
        .rev()
        .take(0x1_0000 + 1)
        .find(|&i| u32_at(z, i) == Some(0x0605_4b50))
        .ok_or("this is not a zip file, or it is cut off")?;
    let count = u16_at(z, end + 10).ok_or(DAMAGED)?;
    let mut at = u32_at(z, end + 16).ok_or(DAMAGED)? as usize;
    if count == u16::MAX || at == MOST as usize {
        return Err("this zip is too big to open here: unzip it and open the .vpk inside".into());
    }
    let mut out = Vec::new();
    for _ in 0..count {
        if u32_at(z, at) != Some(0x0201_4b50) {
            return Err(DAMAGED.into());
        }
        let field = |o| u16_at(z, at + o).ok_or(DAMAGED);
        let long = |o| u32_at(z, at + o).ok_or(DAMAGED);
        let n = field(28)? as usize;
        let name = z.get(at + 46..at + 46 + n).ok_or(DAMAGED)?;
        out.push(Entry {
            name: String::from_utf8_lossy(name).into_owned(),
            method: field(10)?,
            flags: field(8)?,
            crc: long(16)?,
            packed: long(20)?,
            size: long(24)?,
            at: long(42)?,
        });
        at += 46 + n + field(30)? as usize + field(32)? as usize;
    }
    Ok(out)
}

fn data(z: &[u8], e: &Entry) -> Result<Vec<u8>, String> {
    if e.flags & 1 != 0 {
        return Err("the zip has a password: unzip it and open the .vpk inside".into());
    }
    let at = e.at as usize;
    if u32_at(z, at) != Some(0x0403_4b50) || u64::from(e.size) == MOST {
        return Err(DAMAGED.into());
    }
    let skip = u16_at(z, at + 26).ok_or(DAMAGED)? as usize + u16_at(z, at + 28).ok_or(DAMAGED)? as usize;
    let packed = z.get(at + 30 + skip..).and_then(|d| d.get(..e.packed as usize)).ok_or(DAMAGED)?;
    let out = match e.method {
        0 => packed.to_vec(),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(packed, e.size as usize).map_err(|_| DAMAGED)?,
        m => return Err(format!("the zip is packed in a way Deadforge does not read (method {m}): unzip it and open the .vpk inside")),
    };
    if out.len() != e.size as usize || crc32fast::hash(&out) != e.crc {
        return Err(DAMAGED.into());
    }
    Ok(out)
}

/// The file name alone, so nothing is written outside the folder.
fn leaf(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

type Parts = Vec<(String, Vec<u8>)>;

/// The mod's archive in a zip: its index file and the numbered parts beside it, by name.
fn the_mod(z: &[u8]) -> Result<(String, Parts), String> {
    let all = entries(z)?;
    let vpks: Vec<&Entry> = all.iter().filter(|e| leaf(&e.name).to_ascii_lowercase().ends_with(".vpk") && !e.name.starts_with("__MACOSX/")).collect();
    let dirs: Vec<&&Entry> = vpks.iter().filter(|e| e.name.to_ascii_lowercase().ends_with("_dir.vpk")).collect();
    let index = match (dirs.as_slice(), vpks.as_slice()) {
        ([one], _) => **one,
        ([], [one]) => *one,
        (_, []) => return Err("this zip holds no mod: there is no .vpk file in it".into()),
        _ => {
            let names: Vec<&str> = vpks.iter().map(|e| e.name.as_str()).take(6).collect();
            return Err(format!("this zip holds more than one mod ({}): unzip it and open the one you want", names.join(", ")));
        }
    };
    let name = leaf(&index.name).to_string();
    if name.contains(':') {
        return Err(DAMAGED.into());
    }
    let folder = &index.name[..index.name.len() - name.len()];
    let stem = name.to_ascii_lowercase().strip_suffix("_dir.vpk").map(str::to_string);
    let part = |other: &str| {
        let number = stem.as_ref().and_then(|s| other.to_ascii_lowercase().strip_prefix(&format!("{s}_"))?.strip_suffix(".vpk").map(str::to_string));
        number.is_some_and(|n| n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit()))
    };
    let mut files = vec![(name.clone(), data(z, index)?)];
    for e in vpks.iter().filter(|e| e.name.strip_prefix(folder).is_some_and(part)) {
        files.push((leaf(&e.name).to_string(), data(z, e)?));
    }
    Ok((name, files))
}

/// Where the mod of this zip is unpacked: the same place every time it is opened.
pub fn folder_of(zip: &Path) -> PathBuf {
    let full = zip.canonicalize().unwrap_or_else(|_| zip.to_path_buf());
    let stem: String = zip.file_stem().unwrap_or_default().to_string_lossy().chars().take(40).collect();
    let id = crc32fast::hash(full.to_string_lossy().to_lowercase().as_bytes());
    super::extra::data_for(zip).join("imports").join(format!("{stem}_{id:08x}"))
}

/// The file to open for `path`: itself, or for a `.zip` the mod unpacked from it.
pub fn vpk_of(path: &str) -> Result<String, String> {
    let zip = Path::new(path);
    if !zip.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip")) {
        return Ok(path.to_string());
    }
    let z = std::fs::read(zip).map_err(|e| format!("{path}: {e}"))?;
    let (name, files) = the_mod(&z)?;
    let dir = folder_of(zip);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for (file, bytes) in files {
        let to = dir.join(&file);
        // An unchanged one stays as it is: it may be the mod that is open now.
        if std::fs::read(&to).is_ok_and(|there| there == bytes) {
            continue;
        }
        std::fs::write(&to, bytes).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    Ok(dir.join(name).display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_golden::harness::Harness;
    use crate::creator_tests::{error, mute, open, open_with, Files, LINE};
    use serde_json::json;

    fn zip_of(f: &Files, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let p = f.0.join("mods").join(name);
        let files: Vec<(String, Vec<u8>)> = files.iter().map(|(n, b)| (n.to_string(), b.to_vec())).collect();
        crate::write_stored_zip(&p, &files).unwrap();
        p
    }

    fn unpacks_to_test_saves(zip: &Path) {
        std::fs::create_dir_all(folder_of(zip).join("test-saves")).unwrap();
    }

    #[test]
    fn an_exported_zip_opens_as_the_mod_it_holds() {
        let f = Files::new();
        let h = Harness::new();
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        mute(&h, LINE);
        h.call("edits_save", json!({})).ok();
        let zip = f.0.join("mods").join("out.zip");
        h.call("export_dmm", json!({ "output": zip })).ok();
        unpacks_to_test_saves(&zip);
        let h = Harness::new();
        let r = open_with(&h, &f, &zip, json!({})).ok().clone();
        let vpk = folder_of(&zip).join("pak01_dir.vpk");
        assert_eq!(r["layers"]["mod_path"], json!(vpk.display().to_string()));
        let v = s2_vpk::VpkArchive::open(&vpk).unwrap();
        assert!(v.get(LINE).is_some() && v.get("one_dir.vpk.txt").is_some());
        // Again, with the file there already.
        open_with(&h, &f, &zip, json!({})).ok();
    }

    #[test]
    fn a_zip_without_a_mod_says_so() {
        let f = Files::new();
        let h = Harness::new();
        for (name, files, said) in [
            ("text.zip", vec![("readme.txt", &b"hi"[..])], "holds no mod"),
            ("two.zip", vec![("a_dir.vpk", &b"1"[..]), ("b_dir.vpk", &b"2"[..])], "more than one mod"),
        ] {
            let zip = zip_of(&f, name, &files);
            let e = error(open_with(&h, &f, &zip, json!({})));
            assert!(e.contains(said), "{e}");
        }
        let junk = f.0.join("mods").join("junk.zip");
        std::fs::write(&junk, b"not a zip at all, only some words").unwrap();
        assert!(error(open_with(&h, &f, &junk, json!({}))).contains("not a zip"));
    }

    #[test]
    fn a_deflated_zip_and_its_parts_are_unpacked_and_damage_is_found() {
        let body = vec![7u8; 4000];
        let packed = miniz_oxide::deflate::compress_to_vec(&body, 6);
        let e = Entry { name: "x".into(), method: 8, flags: 0, crc: crc32fast::hash(&body), packed: packed.len() as u32, size: 4000, at: 0 };
        let mut z = 0x0403_4b50u32.to_le_bytes().to_vec();
        z.resize(30, 0);
        z.extend_from_slice(&packed);
        assert_eq!(data(&z, &e).unwrap(), body);
        assert!(data(&z, &Entry { crc: 1, ..e }).is_err());

        let f = Files::new();
        let zip = zip_of(&f, "parts.zip", &[("m/pak02_dir.vpk", b"d"), ("m/pak02_000.vpk", b"0"), ("m/notes.txt", b"n"), ("../pak02_001.vpk", b"1")]);
        let (name, files) = the_mod(&std::fs::read(zip).unwrap()).unwrap();
        assert_eq!((name.as_str(), files.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>()), ("pak02_dir.vpk", vec!["pak02_dir.vpk", "pak02_000.vpk"]));
    }
}
