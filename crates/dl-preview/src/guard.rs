//! Keeps a damaged file from ending the app: the model reader trusts the sizes and offsets a file states.

use std::panic::{catch_unwind, AssertUnwindSafe};

use s2_model::{Limits, Model};

use crate::PreviewError;

/// A panic in the model reader becomes an error.
pub(crate) fn contained<T>(f: impl FnOnce() -> Result<T, PreviewError>) -> Result<T, PreviewError> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(PreviewError::Decode("this file is damaged".into())))
}

fn is_kv3(block: &[u8]) -> bool {
    block.get(1..4) == Some(b"3VK") || block.starts_with(b"VKV\x03")
}

fn check_blocks(file: &[u8], max_heap: Option<u64>, skip: impl Fn(&[u8; 4]) -> bool) -> Result<(), PreviewError> {
    let res = s2_resource::Resource::parse(file).map_err(|e| PreviewError::Decode(e.to_string()))?;
    for (i, info) in res.blocks().iter().enumerate().filter(|(_, b)| !skip(&b.kind.0)) {
        let Some(block) = res.block(i).filter(|b| is_kv3(b)) else { continue };
        s2_kv3::decode_with(block, s2_kv3::DecodeOptions::lenient(max_heap)).map_err(|e| PreviewError::Decode(format!("block {i} ({}): {e}", info.kind)))?;
    }
    Ok(())
}

/// Every key-value block of a file decodes within bounds.
pub(crate) fn check_file(file: &[u8]) -> Result<(), PreviewError> {
    check_blocks(file, None, |_| false)
}

/// The model's key values and buffers decode within bounds, so no size in them is made up.
pub(crate) fn check_model(vmdl_c: &[u8], max_heap: Option<u64>) -> Result<(), PreviewError> {
    let bad = |e: s2_model::Error| PreviewError::Decode(e.to_string());
    let model = Model::parse_with(vmdl_c, Limits::new(max_heap).with_lenient(true)).map_err(bad)?;
    for b in model.buffers().map_err(bad)? {
        model.decode_buffer(b.at).map_err(bad)?;
    }
    // The model itself holds these three decoded.
    check_blocks(vmdl_c, max_heap, |k| [b"DATA", b"CTRL", b"MDAT"].contains(&k))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_becomes_an_error() {
        let r: Result<(), _> = contained(|| [(); 0][std::hint::black_box(1)..].first().copied().ok_or(PreviewError::Decode("none".into())));
        assert_eq!(r.unwrap_err().to_string(), "decode failed: this file is damaged");
    }

    #[test]
    #[ignore = "reads every model of the installed game"]
    fn every_game_model_the_reader_opens_passes() {
        let corpus = s2_testkit::Corpus::open().expect("the game");
        let vpk = s2_vpk::VpkArchive::open(corpus.install().game_vpk()).unwrap();
        let (mut models, mut both, mut old, mut new) = (0, 0, std::time::Duration::ZERO, std::time::Duration::ZERO);
        let mut refused = Vec::new();
        for e in vpk.entries().iter().filter(|e| e.path().ends_with(".vmdl_c")) {
            let b = vpk.read(e).unwrap();
            models += 1;
            let t = std::time::Instant::now();
            let opens = contained(|| morphic::model::decode(&b).map(|_| ()).map_err(|e| PreviewError::Decode(e.to_string()))).is_ok();
            old += t.elapsed();
            let t = std::time::Instant::now();
            let r = check_model(&b, None);
            new += t.elapsed();
            match r {
                Ok(()) => both += usize::from(opens),
                Err(x) if opens => refused.push(format!("{}: {x}", e.path())),
                Err(_) => {}
            }
        }
        eprintln!("{models} models, {both} open; reader {old:?}, guard {new:?}; refused {refused:#?}");
        assert!(models > 5_000 && both > 5_000 && refused.is_empty());
    }
}
