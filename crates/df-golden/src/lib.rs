//! Recorded workflow outputs: a manifest of one run, and a file-by-file comparison of two runs.

use std::collections::BTreeSet;
use std::path::Path;

use s2_kv3::{Flag, Val, Value};
use s2_resource::{rerl, FourCC, Resource};
use s2_vpk::VpkArchive;

/// Files of a run the comparison does not look at.
const SKIP: &[&str] = &["manifest.txt"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Identical,
    /// Same blocks and the same KV3 content; only KV3 version, compression, string order or padding differ.
    Equivalent,
    Different(String),
    /// Both runs left this step out, for the reason the marker gives.
    Skipped(String),
}

/// What two KV3 blocks with different bytes must share to be equivalent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rule {
    /// Every node: wire type, flag, array kind and value.
    #[default]
    Strict,
    /// The plain values and their flags: number widths, constants and array kinds may differ.
    Values,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub crc: u32,
}

/// Every file under `run`, `/`-separated relative paths, sorted.
pub fn manifest(run: &Path) -> std::io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    walk(run, run, &mut out)?;
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<Entry>) -> std::io::Result<()> {
    for e in std::fs::read_dir(dir)? {
        let p = e?.path();
        if p.is_dir() {
            walk(root, &p, out)?;
            continue;
        }
        let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
        if SKIP.contains(&rel.as_str()) {
            continue;
        }
        let bytes = std::fs::read(&p)?;
        out.push(Entry { path: rel, size: bytes.len() as u64, crc: crc32fast::hash(&bytes) });
    }
    Ok(())
}

pub fn manifest_text(entries: &[Entry]) -> String {
    entries.iter().map(|e| format!("{:08x} {:>12} {}\n", e.crc, e.size, e.path)).collect()
}

/// One file of the old run against the same file of the new run, under the strict rule.
pub fn classify(old: &[u8], new: &[u8]) -> Verdict {
    classify_with(old, new, Rule::Strict)
}

pub fn classify_with(old: &[u8], new: &[u8], rule: Rule) -> Verdict {
    if old == new {
        return Verdict::Identical;
    }
    match equivalent(old, new, rule) {
        Ok(()) => Verdict::Equivalent,
        Err(why) => Verdict::Different(why),
    }
}

fn is_kv3(block: &[u8]) -> bool {
    block.len() >= 4 && block[1..4] == [0x33, 0x56, 0x4B]
}

/// Container padding is shorter than this.
const MAX_PADDING: usize = 16;

// Equal, or one side has fewer than `MAX_PADDING` extra trailing zero bytes.
fn same_tail(a: &[u8], b: &[u8]) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let (head, extra) = long.split_at(short.len());
    head == short && extra.len() < MAX_PADDING && extra.iter().all(|&x| x == 0)
}

// Each flagged node and typed-array item, by path.
fn flags(flag: Option<Flag>, v: &Val, path: String, out: &mut Vec<(String, Flag)>) {
    if let Some(f) = flag {
        out.push((path.clone(), f));
    }
    match v {
        Val::Object(m) => m.iter().for_each(|(k, n)| flags(n.flag, &n.value, format!("{path}.{k}"), out)),
        Val::Array(a) => a.iter().enumerate().for_each(|(i, n)| flags(n.flag, &n.value, format!("{path}[{i}]"), out)),
        Val::Typed(t) => t.items.iter().enumerate().for_each(|(i, x)| flags(t.flag, x, format!("{path}[{i}]"), out)),
        _ => {}
    }
}

// Equal values; doubles compare by value, and NaN equals NaN.
fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Double(x), Value::Double(y)) => x == y || (x.is_nan() && y.is_nan()),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same_value(a, b)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().zip(y).all(|((k, a), (l, b))| k == l && same_value(a, b)),
        _ => a == b,
    }
}

fn same_kv3(x: &[u8], y: &[u8], rule: Rule) -> Result<(), &'static str> {
    let (Ok(a), Ok(b)) = (s2_kv3::decode(x), s2_kv3::decode(y)) else { return Err("KV3 does not decode") };
    if a.header.format != b.header.format {
        return Err("KV3 format differs");
    }
    match rule {
        Rule::Strict if a.root != b.root => Err("KV3 nodes differ"),
        Rule::Values if !same_value(&a.to_value(), &b.to_value()) => Err("KV3 values differ"),
        Rule::Values => {
            let (mut fa, mut fb) = (Vec::new(), Vec::new());
            flags(a.root.flag, &a.root.value, String::new(), &mut fa);
            flags(b.root.flag, &b.root.value, String::new(), &mut fb);
            if fa == fb {
                Ok(())
            } else {
                Err("KV3 value flags differ")
            }
        }
        Rule::Strict => Ok(()),
    }
}

fn equivalent(old: &[u8], new: &[u8], rule: Rule) -> Result<(), String> {
    let (Ok(a), Ok(b)) = (Resource::parse(old), Resource::parse(new)) else {
        return Err("bytes differ (not a resource file)".into());
    };
    if old.get(4..8) != new.get(4..8) {
        return Err("header versions differ".into());
    }
    let kinds = |r: &Resource| r.blocks().iter().map(|b| b.kind.to_string()).collect::<Vec<_>>();
    if kinds(&a) != kinds(&b) {
        return Err(format!("block lists differ: {:?} vs {:?}", kinds(&a), kinds(&b)));
    }
    for (i, info) in a.blocks().iter().enumerate() {
        let (Some(x), Some(y)) = (a.block(i), b.block(i)) else {
            // A null entry must be a null entry of the same stored size on both sides.
            if info.is_null() && b.blocks()[i].is_null() && info.size == b.blocks()[i].size {
                continue;
            }
            return Err(format!("block {i} {}: null entries differ", info.kind));
        };
        if x == y {
            continue;
        }
        let kind = info.kind;
        // A list keeps its entries on an 8-byte file boundary, so moving the block can move them.
        if kind == FourCC::RERL {
            match (rerl::read(x), rerl::read(y)) {
                (Ok(l), Ok(r)) if l == r => continue,
                _ => return Err(format!("block {i} RERL: references differ")),
            }
        }
        if !(is_kv3(x) && is_kv3(y)) {
            return Err(format!("block {i} {kind}: bytes differ"));
        }
        same_kv3(x, y, rule).map_err(|why| format!("block {i} {kind}: {why}"))?;
    }
    if !same_tail(a.trailing(), b.trailing()) {
        return Err("bytes after the last block differ".into());
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Summary {
    pub identical: usize,
    pub equivalent: usize,
    pub different: usize,
    pub skipped: usize,
}

impl Summary {
    pub fn of(results: &[(String, Verdict)]) -> Self {
        let mut s = Self::default();
        for (_, v) in results {
            match v {
                Verdict::Identical => s.identical += 1,
                Verdict::Equivalent => s.equivalent += 1,
                Verdict::Different(_) => s.different += 1,
                Verdict::Skipped(_) => s.skipped += 1,
            }
        }
        s
    }

    /// True when files were compared and none is different.
    pub fn passed(&self) -> bool {
        self.different == 0 && self.identical + self.equivalent > 0
    }
}

/// Entry by entry; an entry on one side only is different.
pub fn compare_vpk(old: &Path, new: &Path, rule: Rule) -> Result<Vec<(String, Verdict)>, String> {
    let open = |p: &Path| VpkArchive::open(p).map_err(|e| format!("{}: {e}", p.display()));
    let (a, b) = (open(old)?, open(new)?);
    let paths: BTreeSet<&str> = a.entries().iter().chain(b.entries()).map(|e| e.path()).collect();
    let mut out = Vec::new();
    for p in paths {
        let verdict = match (a.get(p), b.get(p)) {
            (Some(x), Some(y)) => match (a.read(x), b.read(y)) {
                (Ok(x), Ok(y)) => classify_with(&x, &y, rule),
                (Err(e), _) | (_, Err(e)) => Verdict::Different(format!("unreadable: {e}")),
            },
            (Some(_), None) => Verdict::Different("missing in new run".into()),
            (None, _) => Verdict::Different("only in new run".into()),
        };
        out.push((p.to_string(), verdict));
    }
    Ok(out)
}

/// File by file; `*_dir.vpk` files are compared entry by entry as `<file>!<entry>`.
pub fn compare_runs(old: &Path, new: &Path, rule: Rule) -> std::io::Result<Vec<(String, Verdict)>> {
    compare_in(old, new, rule, false).map(|(v, _)| v)
}

/// Only the files the old run has; also returns how many files only the new run has.
pub fn compare_covered(old: &Path, new: &Path, rule: Rule) -> std::io::Result<(Vec<(String, Verdict)>, usize)> {
    compare_in(old, new, rule, true)
}

fn compare_in(old: &Path, new: &Path, rule: Rule, covered: bool) -> std::io::Result<(Vec<(String, Verdict)>, usize)> {
    let a: BTreeSet<String> = manifest(old)?.into_iter().map(|e| e.path).collect();
    let b: BTreeSet<String> = manifest(new)?.into_iter().map(|e| e.path).collect();
    let extra = b.difference(&a).count();
    let mut out = Vec::new();
    for p in a.union(&b) {
        match (a.contains(p), b.contains(p)) {
            (true, false) => out.push((p.clone(), Verdict::Different("missing in new run".into()))),
            (false, _) if covered => {}
            (false, _) => out.push((p.clone(), Verdict::Different("only in new run".into()))),
            (true, true) if p.ends_with("_dir.vpk") => match compare_vpk(&old.join(p), &new.join(p), rule) {
                Ok(v) => out.extend(v.into_iter().map(|(e, v)| (format!("{p}!{e}"), v))),
                Err(e) => out.push((p.clone(), Verdict::Different(e))),
            },
            (true, true) => {
                let (x, y) = (std::fs::read(old.join(p))?, std::fs::read(new.join(p))?);
                let v = if p.ends_with(".skipped") {
                    classify_skipped(&x, &y)
                } else if p.ends_with(".json") {
                    classify_json(&x, &y)
                } else {
                    classify_with(&x, &y, rule)
                };
                out.push((p.clone(), v));
            }
        }
    }
    Ok((out, extra))
}

/// A step both runs left out: skipped when they give the same reason.
pub fn classify_skipped(old: &[u8], new: &[u8]) -> Verdict {
    if old == new {
        Verdict::Skipped(String::from_utf8_lossy(old).trim().to_string())
    } else {
        Verdict::Different("skipped for another reason".into())
    }
}

/// Recorded replies: equal text, else the first place the values part.
pub fn classify_json(old: &[u8], new: &[u8]) -> Verdict {
    if old == new {
        return Verdict::Identical;
    }
    let (Ok(a), Ok(b)) = (serde_json::from_slice::<serde_json::Value>(old), serde_json::from_slice::<serde_json::Value>(new)) else {
        return Verdict::Different("bytes differ (not JSON)".into());
    };
    match first_difference(&a, &b, String::new()) {
        Some(at) => Verdict::Different(format!("JSON differs at {}", if at.is_empty() { "/" } else { &at })),
        None => Verdict::Different("JSON text differs, values equal".into()),
    }
}

// The JSON pointer of the first value that differs.
fn first_difference(a: &serde_json::Value, b: &serde_json::Value, at: String) -> Option<String> {
    use serde_json::Value as J;
    match (a, b) {
        (J::Object(x), J::Object(y)) => {
            let keys: BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            keys.into_iter().find_map(|k| match (x.get(k), y.get(k)) {
                (Some(p), Some(q)) => first_difference(p, q, format!("{at}/{k}")),
                _ => Some(format!("{at}/{k}")),
            })
        }
        (J::Array(x), J::Array(y)) => {
            let n = x.len().max(y.len());
            (0..n).find_map(|i| match (x.get(i), y.get(i)) {
                (Some(p), Some(q)) => first_difference(p, q, format!("{at}/{i}")),
                _ => Some(format!("{at}/{i}")),
            })
        }
        _ if a == b => None,
        _ => Some(at),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2_kv3::{Compression, Document, Guid, Header, Node, Typed, Version, WireType};

    // A resource file: header, block table, blocks 16-aligned, then `pad` zero bytes.
    fn resource(blocks: &[(&[u8; 4], &[u8])], pad: usize) -> Vec<u8> {
        let mut body = Vec::new();
        let mut table = Vec::new();
        let start = (16 + blocks.len() * 12).next_multiple_of(16);
        for (i, (kind, data)) in blocks.iter().enumerate() {
            let at = start + body.len();
            table.extend_from_slice(*kind);
            table.extend_from_slice(&((at - (16 + i * 12 + 4)) as u32).to_le_bytes());
            table.extend_from_slice(&(data.len() as u32).to_le_bytes());
            body.extend_from_slice(data);
            body.resize(body.len().next_multiple_of(16), 0);
        }
        let mut out = Vec::new();
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&12u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&8u32.to_le_bytes());
        out.extend_from_slice(&(blocks.len() as u32).to_le_bytes());
        out.extend_from_slice(&table);
        out.resize(start, 0);
        out.extend_from_slice(&body);
        out.resize(out.len() + pad, 0);
        let len = (out.len() as u32).to_le_bytes();
        out[..4].copy_from_slice(&len);
        out
    }

    fn header(version: Version, compression: Compression, guid: u8) -> Header {
        Header { version, format: Guid([guid; 16]), compression, dict_id: 0 }
    }

    // `{ m_name = "fire", m_nCount = count }` in one version and compression.
    fn block(count: Node, version: Version, compression: Compression) -> Vec<u8> {
        let root = Node::new(
            WireType::Object,
            Val::Object(vec![("m_name".into(), Node::new(WireType::String, Val::String("fire".into()))), ("m_nCount".into(), count)]),
        );
        Document::new(header(version, compression, 7), root).encode().unwrap()
    }

    fn int32(x: i64) -> Node {
        Node::new(WireType::Int32, Val::Int(x))
    }

    fn v4(x: i64) -> Vec<u8> {
        block(int32(x), Version::V4, Compression::None)
    }

    fn v5(x: i64) -> Vec<u8> {
        block(int32(x), Version::V5, Compression::Lz4 { frame_size: 16384 })
    }

    fn data_file(block: &[u8]) -> Vec<u8> {
        resource(&[(b"DATA", block)], 0)
    }

    // The verdict of a file holding `a` against one holding `b`, under both rules.
    fn verdicts(a: &[u8], b: &[u8]) -> (Verdict, Verdict) {
        (classify(&data_file(a), &data_file(b)), classify_with(&data_file(a), &data_file(b), Rule::Values))
    }

    fn nodes_differ() -> Verdict {
        Verdict::Different("block 0 DATA: KV3 nodes differ".into())
    }

    #[test]
    fn wire_types_count_only_under_the_strict_rule() {
        let old = block(int32(3), Version::V5, Compression::None);
        let typed = |elem: WireType, items: Vec<Val>| Node::new(WireType::ArrayTypedAux, Val::Typed(Typed { elem, flag: None, items }));
        let plain = Node::new(WireType::Array, Val::Array(vec![int32(1), int32(2)]));
        let cases = [
            (int32(3), Node::new(WireType::Int64, Val::Int(3))),
            (Node::new(WireType::Int32, Val::Int(0)), Node::new(WireType::Int64Zero, Val::None)),
            (Node::new(WireType::Float, Val::Float(0.5)), Node::new(WireType::Double, Val::Double(0.5))),
            (typed(WireType::Int32, vec![Val::Int(1), Val::Int(2)]), plain),
        ];
        // Each pair both ways: widened and narrowed, constant and stored, float and double, typed and plain.
        for (a, b) in cases {
            let (a, b) = (block(a, Version::V5, Compression::None), block(b, Version::V5, Compression::None));
            assert_eq!(verdicts(&a, &b), (nodes_differ(), Verdict::Equivalent));
            assert_eq!(verdicts(&b, &a), (nodes_differ(), Verdict::Equivalent));
        }
        assert_eq!(verdicts(&old, &old), (Verdict::Identical, Verdict::Identical));
    }

    #[test]
    fn version_compression_and_string_order_are_equivalent_under_both_rules() {
        let doc = |strings: Vec<String>| {
            let root = Node::new(WireType::Object, Val::Object(vec![("a".into(), Node::new(WireType::String, Val::String("b".into())))]));
            Document { header: header(Version::V5, Compression::None, 7), strings: strings.into(), root }.encode().unwrap()
        };
        let (ab, ba) = (doc(vec!["a".into(), "b".into()]), doc(vec!["b".into(), "a".into()]));
        assert_ne!(ab, ba);
        assert_eq!(verdicts(&ab, &ba), (Verdict::Equivalent, Verdict::Equivalent));
        assert_eq!(verdicts(&v4(3), &v5(3)), (Verdict::Equivalent, Verdict::Equivalent));
        let zstd = block(int32(3), Version::V5, Compression::Zstd);
        assert_eq!(verdicts(&v4(3), &zstd), (Verdict::Equivalent, Verdict::Equivalent));
    }

    #[test]
    fn values_flags_and_format_count_under_both_rules() {
        let flagged = |flag: Option<Flag>, guid: u8| {
            let n = Node { ty: WireType::String, flag, value: Val::String("models/a.vmdl".into()) };
            Document::new(header(Version::V5, Compression::None, guid), Node::new(WireType::Object, Val::Object(vec![("m_hModel".into(), n)])))
                .encode()
                .unwrap()
        };
        let (with, without) = (flagged(Some(Flag::Resource), 7), flagged(None, 7));
        let flags = Verdict::Different("block 0 DATA: KV3 value flags differ".into());
        assert_eq!(verdicts(&with, &without), (nodes_differ(), flags.clone()));
        assert_eq!(verdicts(&without, &with), (nodes_differ(), flags));
        let format = Verdict::Different("block 0 DATA: KV3 format differs".into());
        assert_eq!(verdicts(&without, &flagged(None, 9)), (format.clone(), format));
        assert_eq!(verdicts(&v4(3), &v5(4)), (nodes_differ(), Verdict::Different("block 0 DATA: KV3 values differ".into())));
        let broken = Verdict::Different("block 0 DATA: KV3 does not decode".into());
        assert_eq!(verdicts(&v4(3), &v4(3)[..40]), (broken.clone(), broken));
    }
    #[test]
    fn same_bytes_are_identical() {
        let f = resource(&[(b"RED2", b"meta"), (b"DATA", &v4(3))], 0);
        assert_eq!(classify(&f, &f), Verdict::Identical);
        assert_eq!(classify(b"text", b"text"), Verdict::Identical);
    }

    #[test]
    fn kv3_version_compression_and_padding_are_equivalent() {
        assert_ne!(v4(3), v5(3));
        let old = resource(&[(b"RED2", b"meta"), (b"DATA", &v4(3))], 0);
        assert_eq!(classify(&old, &resource(&[(b"RED2", b"meta"), (b"DATA", &v5(3))], 0)), Verdict::Equivalent);
        assert_eq!(classify(&old, &resource(&[(b"RED2", b"meta"), (b"DATA", &v4(3))], 15)), Verdict::Equivalent);
    }

    #[test]
    fn changed_values_blocks_and_text_are_different() {
        let old = resource(&[(b"RED2", b"meta"), (b"DATA", &v4(3))], 0);
        let diff = |new: &[u8]| matches!(classify(&old, new), Verdict::Different(_));
        assert!(diff(&resource(&[(b"RED2", b"meta"), (b"DATA", &v5(4))], 0)));
        assert!(diff(&resource(&[(b"RED2", b"mexa"), (b"DATA", &v4(3))], 0)));
        assert!(diff(&resource(&[(b"DATA", &v4(3)), (b"RED2", b"meta")], 0)));
        assert!(diff(&resource(&[(b"RED2", b"meta"), (b"DATA", &v4(3)), (b"CTRL", b"x")], 0)));
        let mut tail = old.clone();
        tail.extend_from_slice(b"pixels");
        assert!(diff(&tail));
        let mut version = old.clone();
        version[6] = 2;
        assert!(diff(&version));
        assert_eq!(classify(b"a", b"b"), Verdict::Different("bytes differ (not a resource file)".into()));
    }

    // The same list with its entries at 12 instead of 8, as at a block start off an 8-byte boundary.
    fn at_12(list: &[u8]) -> Vec<u8> {
        [&12u32.to_le_bytes()[..], &list[4..8], &[0; 4], &list[8..]].concat()
    }

    #[test]
    fn reference_lists_compare_by_their_entries() {
        use s2_resource::rerl::{write, ExtRef};
        let list = write(&[ExtRef::named("materials/a.vmat")]);
        let other = write(&[ExtRef::named("materials/b.vmat")]);
        let old = resource(&[(b"RERL", &list), (b"DATA", &v4(3))], 0);
        assert_eq!(classify(&old, &resource(&[(b"RERL", &at_12(&list)), (b"DATA", &v4(3))], 0)), Verdict::Equivalent);
        let changed = classify(&old, &resource(&[(b"RERL", &other), (b"DATA", &v4(3))], 0));
        assert_eq!(changed, Verdict::Different("block 0 RERL: references differ".into()));
    }

    #[test]
    fn reference_lists_must_match_in_order_ids_and_readability() {
        use s2_resource::rerl::{write, ExtRef};
        let (a, b) = (ExtRef::named("materials/a.vmat"), ExtRef::named("materials/b.vmat"));
        let file = |list: &[u8]| resource(&[(b"RERL", list), (b"DATA", &v4(3))], 0);
        let differs = |x: &[u8], y: &[u8]| classify(&file(x), &file(y)) == Verdict::Different("block 0 RERL: references differ".into());
        let ab = write(&[a.clone(), b.clone()]);
        assert!(differs(&ab, &write(&[b.clone(), a.clone()])));
        assert!(differs(&ab, &write(std::slice::from_ref(&a))));
        assert!(differs(&ab, &write(&[a.clone(), ExtRef { id: b.id ^ 1, name: b.name.clone() }])));
        assert!(differs(&ab, &[1, 2, 3]));
        assert!(differs(&[1, 2, 3], &ab));
        assert_eq!(classify(&file(&ab), &file(&ab)), Verdict::Identical);
        assert_eq!(classify(&file(&ab), &file(&at_12(&ab))), Verdict::Equivalent);
    }

    fn with_tail(tail: &[u8]) -> Vec<u8> {
        let mut f = resource(&[(b"DATA", b"hdr")], 0);
        f.extend_from_slice(tail);
        f
    }

    #[test]
    fn tails_are_compared_strictly() {
        let is_diff = |a: &[u8], b: &[u8]| matches!(classify(&with_tail(a), &with_tail(b)), Verdict::Different(_));
        assert_eq!(classify(&with_tail(&[1, 2, 3]), &with_tail(&[1, 2, 3])), Verdict::Identical);
        assert_eq!(classify(&with_tail(&[1, 2, 3, 0, 0, 0]), &with_tail(&[1, 2, 3])), Verdict::Equivalent);
        assert!(is_diff(&[1, 2, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], &[1, 2, 3]));
        assert!(is_diff(&[1, 2, 3], &[1, 2, 4]));
        assert!(is_diff(&[1, 2, 3, 0], &[1, 2, 4, 0]));
        assert!(is_diff(&[0; 16], &[]));
        assert!(is_diff(&[7; 16], &[]));
        assert_eq!(classify(&with_tail(&[0; 15]), &with_tail(&[])), Verdict::Equivalent);
        assert!(is_diff(&[1, 0, 0, 0, 1], &[1]));
    }

    #[test]
    fn null_entries_must_match_in_kind_and_size() {
        // Zero the offset of block 1 (table entry at 16 + 12, offset field after the kind).
        let null = |f: &mut Vec<u8>, size: u32| {
            f[33..37].fill(0);
            f[37..41].copy_from_slice(&size.to_le_bytes());
        };
        let base = resource(&[(b"RED2", b"meta"), (b"DATA", b"data")], 0);
        let (mut a, mut b, mut c) = (base.clone(), base.clone(), base.clone());
        null(&mut a, 4);
        null(&mut b, 4);
        null(&mut c, 9);
        assert_eq!(classify(&a, &b), Verdict::Identical);
        assert!(matches!(classify(&a, &c), Verdict::Different(_)));
        assert!(matches!(classify(&a, &base), Verdict::Different(_)));
        assert!(matches!(classify(&base, &a), Verdict::Different(_)));
    }

    #[test]
    fn an_empty_comparison_does_not_pass() {
        assert!(!Summary::of(&[]).passed());
        let same = [("a".to_string(), Verdict::Identical), ("b".to_string(), Verdict::Equivalent)];
        assert!(Summary::of(&same).passed());
        let bad = [("a".to_string(), Verdict::Identical), ("b".to_string(), Verdict::Different("x".into()))];
        let s = Summary::of(&bad);
        assert!(!s.passed());
        assert_eq!((s.identical, s.equivalent, s.different), (1, 0, 1));
    }

    fn tmp_dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("df-golden-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(root: &Path, rel: &str, bytes: &[u8]) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }

    #[test]
    fn manifest_lists_files_with_size_and_crc() {
        let run = tmp_dir("manifest");
        write(&run, "recolor/particles/a.vpcf_c", b"abc");
        write(&run, "inputs.txt", b"build 1\n");
        write(&run, "manifest.txt", b"old");
        let m = manifest(&run).unwrap();
        assert_eq!(m.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(), ["inputs.txt", "recolor/particles/a.vpcf_c"]);
        assert_eq!((m[1].size, m[1].crc), (3, crc32fast::hash(b"abc")));
        assert_eq!(manifest_text(&m[1..]), format!("{:08x}            3 recolor/particles/a.vpcf_c\n", crc32fast::hash(b"abc")));
        std::fs::remove_dir_all(run).ok();
    }

    #[test]
    fn json_replies_name_the_first_difference() {
        let a = br#"{"ok":{"rows":[{"size":1},{"size":2}]}}"#;
        assert_eq!(classify_json(a, a), Verdict::Identical);
        let b = br#"{"ok":{"rows":[{"size":1},{"size":3}]}}"#;
        assert_eq!(classify_json(a, b), Verdict::Different("JSON differs at /ok/rows/1/size".into()));
        let c = br#"{"ok":{"rows":[{"size":1}]}}"#;
        assert_eq!(classify_json(a, c), Verdict::Different("JSON differs at /ok/rows/1".into()));
        let d = br#"{"err":"no VPK open"}"#;
        assert_eq!(classify_json(a, d), Verdict::Different("JSON differs at /err".into()));
        let spaced = br#"{ "ok": { "rows": [ { "size": 1 }, { "size": 2 } ] } }"#;
        assert_eq!(classify_json(a, spaced), Verdict::Different("JSON text differs, values equal".into()));
        assert_eq!(classify_json(a, b"not json"), Verdict::Different("bytes differ (not JSON)".into()));
    }

    #[test]
    fn skipped_markers_are_listed_not_passed() {
        let (old, new) = (tmp_dir("skip-old"), tmp_dir("skip-new"));
        write(&old, "02_voice/008_voice_replace_wav.skipped", b"the input is missing\n");
        write(&new, "02_voice/008_voice_replace_wav.skipped", b"the input is missing\n");
        write(&old, "02_voice/009_x.skipped", b"one\n");
        write(&new, "02_voice/009_x.skipped", b"two\n");
        write(&old, "02_voice/010_voice_replace.json", b"{}");
        write(&new, "02_voice/010_voice_replace_wav.skipped", b"the input is missing\n");
        let got = compare_runs(&old, &new, Rule::Strict).unwrap();
        let show: Vec<(&str, &Verdict)> = got.iter().map(|(p, v)| (p.as_str(), v)).collect();
        assert_eq!(
            show,
            [
                ("02_voice/008_voice_replace_wav.skipped", &Verdict::Skipped("the input is missing".into())),
                ("02_voice/009_x.skipped", &Verdict::Different("skipped for another reason".into())),
                ("02_voice/010_voice_replace.json", &Verdict::Different("missing in new run".into())),
                ("02_voice/010_voice_replace_wav.skipped", &Verdict::Different("only in new run".into())),
            ]
        );
        let s = Summary::of(&got);
        assert_eq!((s.identical, s.different, s.skipped), (0, 3, 1));
        assert!(!s.passed());
        assert!(!Summary::of(&got[..1]).passed());
        std::fs::remove_dir_all(old).ok();
        std::fs::remove_dir_all(new).ok();
    }

    #[test]
    fn a_scenario_on_one_side_only_is_different_unless_only_covered_files_count() {
        let (old, new) = (tmp_dir("cov-old"), tmp_dir("cov-new"));
        write(&old, "heat/p.vpcf_c", b"same");
        write(&new, "heat/p.vpcf_c", b"same");
        write(&new, "commands/01_open/001_open_vpk.json", b"{}");
        write(&new, "commands/inputs.txt", b"build 1\n");
        let all = compare_runs(&old, &new, Rule::Strict).unwrap();
        assert_eq!(Summary::of(&all).different, 2);
        let (covered, extra) = compare_covered(&old, &new, Rule::Strict).unwrap();
        assert_eq!(covered, [("heat/p.vpcf_c".to_string(), Verdict::Identical)]);
        assert_eq!(extra, 2);
        let (gone, _) = compare_covered(&new, &old, Rule::Strict).unwrap();
        assert_eq!(Summary::of(&gone).different, 2);
        std::fs::remove_dir_all(old).ok();
        std::fs::remove_dir_all(new).ok();
    }

    #[test]
    fn runs_compare_file_by_file_and_vpks_entry_by_entry() {
        let (old, new) = (tmp_dir("old"), tmp_dir("new"));
        let f = resource(&[(b"DATA", &v4(3))], 0);
        write(&old, "heat/p.vpcf_c", &f);
        write(&new, "heat/p.vpcf_c", &resource(&[(b"DATA", &v5(3))], 0));
        write(&old, "hide/q.vpcf_c", &f);
        write(&new, "hide/r.vpcf_c", &f);
        for (dir, data) in [(&old, v4(3)), (&new, v5(3))] {
            std::fs::create_dir_all(dir.join("pack")).unwrap();
            let files = vec![("particles/p.vpcf_c".to_string(), resource(&[(b"DATA", &data)], 0)), ("readme.txt".to_string(), b"same".to_vec())];
            s2_vpk::write_vpk(dir.join("pack/pak01_dir.vpk"), &files).unwrap();
        }
        let got = compare_runs(&old, &new, Rule::Strict).unwrap();
        let show: Vec<(&str, &Verdict)> = got.iter().map(|(p, v)| (p.as_str(), v)).collect();
        assert_eq!(
            show,
            [
                ("heat/p.vpcf_c", &Verdict::Equivalent),
                ("hide/q.vpcf_c", &Verdict::Different("missing in new run".into())),
                ("hide/r.vpcf_c", &Verdict::Different("only in new run".into())),
                ("pack/pak01_dir.vpk!particles/p.vpcf_c", &Verdict::Equivalent),
                ("pack/pak01_dir.vpk!readme.txt", &Verdict::Identical),
            ]
        );
        std::fs::remove_dir_all(old).ok();
        std::fs::remove_dir_all(new).ok();
    }
}
