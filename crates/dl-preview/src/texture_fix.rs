//! Textures whose mips are stored LZ4-compressed.
//!
//! In these files the DATA block's extra-data table has an entry of type 4
//! pointing at: `u32 method` (1 = LZ4), `u32 size-table offset`, `u32 mip count`,
//! then (at `4 + offset` from the entry payload) one `u32` stored size per mip.
//! The entry's own size field only covers the 12 byte head, so morphic's
//! stored-mip reader slices it too short and gives up. We unpack the mips
//! ourselves and rebuild the file with raw mips, which morphic decodes normally.

use morphic::{TextureFlags, TextureFormat};

fn u32_at(b: &[u8], off: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(off..off.checked_add(4)?)?.try_into().ok()?) as usize)
}

/// Raw byte size of one mip (single face, single slice).
fn mip_bytes(format: TextureFormat, w: usize, h: usize) -> Option<usize> {
    let blocks = |bytes: usize| w.div_ceil(4).max(1) * h.div_ceil(4).max(1) * bytes;
    Some(match format {
        TextureFormat::Dxt1 | TextureFormat::Ati1n => blocks(8),
        TextureFormat::Dxt5 | TextureFormat::Ati2n | TextureFormat::Bc6h | TextureFormat::Bc7 => blocks(16),
        TextureFormat::Rgba8888 | TextureFormat::Bgra8888 => w * h * 4,
        TextureFormat::Rgba16161616F => w * h * 8,
        _ => return None,
    })
}

/// The same texture with every mip stored raw, or `None` if it is not an
/// LZ4-mip texture we understand (cubemaps and volumes are left alone).
pub(crate) fn unpack_mips(file: &[u8]) -> Option<Vec<u8>> {
    let info = morphic::inspect(file).ok()?;
    if info.flags.contains(TextureFlags::CUBE_TEXTURE) || info.flags.contains(TextureFlags::VOLUME_TEXTURE) || info.depth > 1 {
        return None;
    }

    // Resource header: u32 file size, u16 ver, u16 hdr ver, u32 block table offset, u32 block count.
    let table = 8usize.checked_add(u32_at(file, 8)?)?;
    let count = u32_at(file, 12)?;
    let mut data = None;
    for i in 0..count {
        let e = table.checked_add(i.checked_mul(12)?)?;
        if file.get(e..e + 4)? == b"DATA" {
            let start = (e + 4).checked_add(u32_at(file, e + 4)?)?;
            let size = u32_at(file, e + 8)?;
            data = Some((start, size));
        }
    }
    let (start, size) = data?;
    let d = file.get(start..start.checked_add(size)?)?;
    let pixels_at = start + size;

    // DATA extra-data table: u32 offset (from byte 32) and u32 count at 32 / 36.
    let extras = 32usize.checked_add(u32_at(d, 32)?)?;
    let n_extras = u32_at(d, 36)?;
    let mut sizes_at = None;
    for i in 0..n_extras {
        let e = extras.checked_add(i.checked_mul(12)?)?;
        if u32_at(d, e)? != 4 {
            continue;
        }
        let payload = (e + 4).checked_add(u32_at(d, e + 4)?)?;
        let method = u32_at(d, payload)?;
        let mips = u32_at(d, payload + 8)?;
        if method != 1 || mips != usize::from(info.mip_count) {
            return None; // Zstd or odd layout: not handled
        }
        sizes_at = Some(payload.checked_add(4)?.checked_add(u32_at(d, payload + 4)?)?);
    }
    let sizes_at = sizes_at?;

    let mut out = file.get(..pixels_at)?.to_vec();
    let mut cursor = pixels_at;
    // Mips are stored smallest first.
    for mip in (0..info.mip_count).rev() {
        let w = (usize::from(info.width) >> mip).max(1);
        let h = (usize::from(info.height) >> mip).max(1);
        let raw = mip_bytes(info.format, w, h)?;
        let stored = u32_at(d, sizes_at + usize::from(mip) * 4)?.min(raw);
        let chunk = file.get(cursor..cursor.checked_add(stored)?)?;
        cursor += stored;
        if stored < raw {
            let un = lz4_flex::block::decompress(chunk, raw).ok()?;
            if un.len() != raw {
                return None;
            }
            out.extend_from_slice(&un);
        } else {
            out.extend_from_slice(chunk);
        }
    }
    Some(out)
}

/// What [`mark_mips_raw`] did.
#[derive(Debug, PartialEq)]
pub(crate) enum MipTable {
    /// The file has no LZ4 mip size table: nothing to do.
    NoTable,
    /// The table now lists the raw sizes.
    Fixed,
    /// There is a table, but the file is not laid out as expected.
    Unexpected,
}

/// After a texture's mips were rewritten raw, its LZ4 size table (if the original had one)
/// still lists the old compressed sizes, so the game would read the raw mips as LZ4 and draw
/// garbage. Set every entry to the raw size: a mip whose stored size equals its raw size is
/// read as-is, by the game and by [`unpack_mips`].
pub(crate) fn mark_mips_raw(file: &mut [u8]) -> MipTable {
    use MipTable::*;
    let Ok(info) = morphic::inspect(file) else { return Unexpected };
    let Some(table) = u32_at(file, 8).and_then(|o| 8usize.checked_add(o)) else { return Unexpected };
    let Some(count) = u32_at(file, 12) else { return Unexpected };
    let mut data = None;
    for i in 0..count {
        let e = table + i * 12;
        if file.get(e..e + 4) == Some(b"DATA".as_slice()) {
            if let (Some(o), Some(s)) = (u32_at(file, e + 4), u32_at(file, e + 8)) {
                data = Some((e + 4 + o, s));
            }
        }
    }
    let Some((start, size)) = data else { return Unexpected };
    let d = &file[start..];
    let (Some(xo), Some(n)) = (u32_at(d, 32), u32_at(d, 36)) else { return Unexpected };
    let extras = 32 + xo;
    let mut sizes_at = None;
    for i in 0..n {
        let e = extras + i * 12;
        if u32_at(d, e) != Some(4) {
            continue;
        }
        let Some(payload) = u32_at(d, e + 4).map(|o| e + 4 + o) else { return Unexpected };
        if u32_at(d, payload + 8) != Some(usize::from(info.mip_count)) {
            return Unexpected;
        }
        sizes_at = u32_at(d, payload + 4).map(|o| payload + 4 + o);
        if sizes_at.is_none() {
            return Unexpected;
        }
    }
    let Some(sizes_at) = sizes_at else { return NoTable };
    let mut raws = Vec::new();
    for mip in 0..info.mip_count {
        let w = (usize::from(info.width) >> mip).max(1);
        let h = (usize::from(info.height) >> mip).max(1);
        let Some(r) = mip_bytes(info.format, w, h) else { return Unexpected };
        raws.push(r);
    }
    if file.len() != start + size + raws.iter().sum::<usize>() {
        return Unexpected;
    }
    for (mip, r) in raws.iter().enumerate() {
        let at = start + sizes_at + mip * 4;
        let Some(slot) = file.get_mut(at..at + 4) else { return Unexpected };
        slot.copy_from_slice(&(*r as u32).to_le_bytes());
    }
    Fixed
}
