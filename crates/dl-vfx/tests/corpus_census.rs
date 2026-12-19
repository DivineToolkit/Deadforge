//! Census of the installed game's resource files, read through the decoders Deadforge uses today.

use morphic::resource::Resource;
use s2_testkit::{Corpus, Filter, Report};

// These kinds, every 10th file, at most 300 per kind.
const KINDS: &[&str] = &["vpcf_c", "vmat_c", "vdata_c", "vmdl_c", "vnmclip_c", "vnmgraph_c", "vsndevts_c", "vsmart_c", "vnmskel_c", "vcd_c"];

fn sample() -> Filter {
    Filter { extensions: KINDS.iter().map(|k| k.to_string()).collect(), every_nth: 10, max_per_extension: Some(300) }
}

#[test]
#[ignore = "reads the installed game"]
fn container_parse_census() {
    let Some(c) = Corpus::open() else { return };
    let mut r = Report::default();
    c.for_each(&sample(), |item| {
        let header = item.bytes.get(4..8).map(|h| (u16::from_le_bytes([h[0], h[1]]), u16::from_le_bytes([h[2], h[3]])));
        let group = match header {
            Some((hv, rv)) => format!("{}/h{hv}/r{rv}", item.extension),
            None => item.extension.to_string(),
        };
        match Resource::parse(item.bytes) {
            Ok(_) => r.pass(&group),
            Err(e) => r.fail(&group, item.path, &e.to_string()),
        }
    });
    r.print();
    assert!(r.passed() > 0);
}

#[test]
#[ignore = "reads the installed game"]
fn kv3_version_census() {
    let Some(c) = Corpus::open() else { return };
    let mut r = Report::default();
    c.for_each(&sample(), |item| {
        let Ok(res) = Resource::parse(item.bytes) else { return };
        for (i, info) in res.blocks().iter().enumerate() {
            let Some(block) = res.get_block_by_index(i) else { continue };
            // Binary KV3 starts with `vv 33 56 4B`, vv = version.
            if block.len() < 24 || block[1..4] != [0x33, 0x56, 0x4B] {
                continue;
            }
            let method = match u32::from_le_bytes([block[20], block[21], block[22], block[23]]) {
                0 => "none",
                1 => "lz4",
                2 => "zstd",
                _ => "other",
            };
            let kind = String::from_utf8_lossy(&info.kind).into_owned();
            let group = format!("{}/{kind}/v{}/{method}", item.extension, block[0]);
            match morphic::kv3::decode(block) {
                Ok(_) => r.pass(&group),
                Err(e) => r.fail(&group, item.path, &e.to_string()),
            }
        }
    });
    r.print();
    assert!(r.passed() > 0);
}
