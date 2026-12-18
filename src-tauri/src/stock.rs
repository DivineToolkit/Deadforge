use dl_vpk::{VpkArchive, VpkEntry};
use morphic::{resource::Resource, VsndAudio};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Image,
    Voice,
    Style,
}

/// Called only for a file with a counterpart at the same game path.
pub fn skip(game: &VpkArchive, entry: &VpkEntry, data: &[u8], omit_bundled: bool) -> bool {
    let path = &entry.path;
    let voice = path.starts_with("sounds/vo/") && path.ends_with(".vsnd_c");
    let kind = if path.starts_with("panorama/images/") && path.ends_with(".vtex_c") {
        Some(Kind::Image)
    } else if voice {
        Some(Kind::Voice)
    } else if path.starts_with("panorama/styles/") && path.ends_with(".vcss_c") {
        Some(Kind::Style) // a style the mod changed always stays in
    } else {
        None
    };
    if omit_bundled
        && (path.starts_with("panorama/images/")
            || voice
            || (path.starts_with("soundevents/vo/") && path.ends_with(".vsndevts_c")))
    {
        return true;
    }
    let Some(kind) = kind else { return false };
    let Ok(stock) = game.read(entry) else {
        return false;
    };
    equivalent(data, &stock, kind).unwrap_or(false)
}

fn equivalent(a: &[u8], b: &[u8], kind: Kind) -> Option<bool> {
    let x = Resource::parse(a).ok()?;
    let y = Resource::parse(b).ok()?;
    // Compiler provenance may differ, and so may the source map of a style. Preserve all other resource blocks,
    // including voice DATA and any references used at runtime.
    // Only an image or a voice clip has a payload that may be encoded differently.
    let payload = match kind {
        Kind::Image => Some(*b"DATA"),
        Kind::Voice => Some(*b"CTRL"),
        Kind::Style => None,
    };
    let count = |r: &Resource| r.blocks().iter().filter(|v| v.kind == payload.unwrap_or(*b"DATA")).count();
    let other = |kind: [u8; 4]| {
        Some(kind) != payload && kind != *b"RED2" && kind != *b"REDI" && (kind != *b"SrMa" || payload.is_some())
    };
    if a.get(4..8)? != b.get(4..8)?
        || count(&x) != 1
        || count(&y) != 1
    {
        return Some(false);
    }
    let mut right = y.blocks().iter().enumerate().filter(|(_, v)| other(v.kind));
    for (i, block) in x.blocks().iter().enumerate().filter(|(_, v)| other(v.kind)) {
        let (j, second) = right.next()?;
        if block.kind != second.kind || x.get_block_by_index(i)? != y.get_block_by_index(j)? {
            return Some(false);
        }
    }
    if right.next().is_some() {
        return Some(false);
    }
    let Some(payload) = payload else { return Some(true) };
    if kind == Kind::Image {
        return Some(dl_preview::same_ui_image(a, b));
    }
    // Preserve loop points, envelopes, timing, channels and other playback settings.
    if morphic::kv3::decode(x.find_block(payload)?).ok()?
        != morphic::kv3::decode(y.find_block(payload)?).ok()?
    {
        return Some(false);
    }
    Some(
        match (
            morphic::extract_vsnd_audio(a).ok()?,
            morphic::extract_vsnd_audio(b).ok()?,
        ) {
            (VsndAudio::Mp3(l), VsndAudio::Mp3(r)) => l == r,
            (VsndAudio::WavPcm16 { wav: l, .. }, VsndAudio::WavPcm16 { wav: r, .. }) => l == r,
            _ => false,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use dl_vpk::{write_vpk, Layers};
    use morphic::kv3::{self, Format, Value};
    use std::collections::BTreeMap;

    /// A resource file: the header, the block table, the blocks, then `tail`.
    fn resource(blocks: &[([u8; 4], &[u8])], tail: &[u8]) -> Vec<u8> {
        let mut table = Vec::new();
        let mut body = Vec::new();
        let start = 16 + blocks.len() * 12;
        for (i, (kind, data)) in blocks.iter().enumerate() {
            let field = 16 + i * 12 + 4; // offsets count from their own field
            table.extend_from_slice(kind);
            table.extend_from_slice(&((start + body.len() - field) as u32).to_le_bytes());
            table.extend_from_slice(&(data.len() as u32).to_le_bytes());
            body.extend_from_slice(data);
        }
        let mut out = ((start + body.len()) as u32).to_le_bytes().to_vec();
        out.extend_from_slice(&12u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&8u32.to_le_bytes());
        out.extend_from_slice(&(blocks.len() as u32).to_le_bytes());
        out.extend([table, body, tail.to_vec()].concat());
        out
    }

    /// Two MPEG1 Layer III frames; `byte` is inside the audio data.
    fn mp3(byte: u8) -> Vec<u8> {
        let mut frame = vec![0xFF, 0xFB, 0x90, 0x00];
        frame.resize(417, 0);
        let mut d = frame.repeat(2);
        d[100] = byte;
        d
    }

    fn clip(provenance: &[u8], data: &[u8], loop_start: i64, audio: &[u8]) -> Vec<u8> {
        let ctrl = Value::Object(vec![(
            "m_vSound".into(),
            Value::Object(vec![
                ("m_nLoopStart".into(), Value::Int(loop_start)),
                ("m_nStreamingSize".into(), Value::UInt(audio.len() as u64)),
            ]),
        )]);
        let ctrl = kv3::encode(&ctrl, &Format([7; 16]));
        resource(&[(*b"RED2", provenance), (*b"CTRL", &ctrl), (*b"DATA", data)], audio)
    }

    fn style(provenance: &[u8], css: &[u8]) -> Vec<u8> {
        resource(&[(*b"RED2", provenance), (*b"DATA", css), (*b"SrMa", provenance)], &[])
    }

    fn image(alpha: u8, fast: bool) -> Vec<u8> {
        use image::codecs::png::{CompressionType, FilterType, PngEncoder};
        use image::ImageEncoder;
        let mut pixels = vec![255; 32 * 32 * 4];
        pixels[3] = alpha;
        let mut png = Vec::new();
        let level = if fast { CompressionType::Fast } else { CompressionType::Best };
        PngEncoder::new_with_quality(&mut png, level, FilterType::NoFilter)
            .write_image(&pixels, 32, 32, image::ExtendedColorType::Rgba8)
            .unwrap();
        morphic::encode_vtex_png_rgba8888_from_png(&png, morphic::TextureFlags::empty()).unwrap()
    }

    #[test]
    fn same_audio_needs_the_same_bytes_settings_and_blocks() {
        let stock = clip(b"valve", b"x", -1, &mp3(0));
        let same = |other: &[u8]| equivalent(&stock, other, Kind::Voice);
        assert_eq!(same(&clip(b"someone else", b"x", -1, &mp3(0))), Some(true));
        assert_eq!(same(&clip(b"valve", b"x", -1, &mp3(1))), Some(false), "other audio");
        assert_eq!(same(&clip(b"valve", b"x", 0, &mp3(0))), Some(false), "now it loops");
        assert_eq!(same(&clip(b"valve", b"y", -1, &mp3(0))), Some(false), "other DATA");
        // Not something we can decode: never called equal.
        assert_ne!(same(&clip(b"valve", b"x", -1, b"not an mp3")), Some(true));
        assert_ne!(same(&stock[..40]), Some(true));
    }

    const CARD: &str = "panorama/images/heroes/nurse_card_psd.vtex_c";
    const ICON: &str = "panorama/images/hud/icon_psd.vtex_c";
    const LINE: &str = "sounds/vo/nurse/a.vsnd_c";
    const LINE2: &str = "sounds/vo/nurse/b.vsnd_c";
    const EVENTS: &str = "soundevents/vo/nurse.vsndevts_c";
    const MODEL: &str = "models/nurse.vmdl_c";
    const STYLE: &str = "panorama/styles/base.vcss_c";
    const STYLE2: &str = "panorama/styles/card.vcss_c";
    const NEW: &str = "panorama/images/heroes/nurse_new_psd.vtex_c";
    const SKIN: &str = "models/nurse_skin.vtex_c";

    fn packed(edits: &[(&str, Vec<u8>)], omit: bool) -> Vec<(String, Vec<u8>)> {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("df_stock_{}_{n}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let write = |name: &str, files: Vec<(&str, Vec<u8>)>| {
            let files: Vec<_> = files.into_iter().map(|(p, d)| (p.to_string(), d)).collect();
            let path = root.join(name);
            write_vpk(&path, &files).unwrap();
            VpkArchive::open(&path).unwrap()
        };
        let game = write("game_dir.vpk", vec![
            (CARD, image(255, true)),
            (ICON, image(255, true)),
            (LINE, clip(b"valve", b"x", -1, &mp3(0))),
            (LINE2, clip(b"valve", b"x", -1, &mp3(0))),
            (EVENTS, b"game events".to_vec()),
            (MODEL, b"game model".to_vec()),
            (STYLE, style(b"valve", b".a{}")),
            (STYLE2, style(b"valve", b".a{}")),
            (SKIN, image(255, true)),
        ]);
        let top = write("mod_dir.vpk", vec![
            (CARD, image(255, false)),                         // repacked, same picture
            (ICON, image(9, false)),                           // another picture
            (LINE, clip(b"tool", b"x", -1, &mp3(0))),    // repacked, same audio
            (LINE2, clip(b"tool", b"x", -1, &mp3(5))),   // another line
            (EVENTS, b"mod events".to_vec()),
            (MODEL, b"mod model".to_vec()),
            (STYLE, style(b"tool", b".b{}")),                  // changed by the mod
            (STYLE2, style(b"tool", b".a{}")),                 // only compiled again
            (NEW, image(255, false)),                          // no such file in the game
            (SKIN, image(255, false)),                         // not a UI image
        ]);
        let edits: BTreeMap<String, Vec<u8>> = edits.iter().map(|(p, d)| (p.to_string(), d.clone())).collect();
        let out = root.join("out_dir.vpk");
        super::super::write_pack(&out, &Layers::new(top, Some(game)), edits, false, omit).unwrap();
        let back = VpkArchive::open(&out).unwrap();
        let mut files: Vec<_> = back.entries().iter().map(|e| (e.path.clone(), back.read_verified(e).unwrap())).collect();
        files.sort();
        drop(back);
        std::fs::remove_dir_all(&root).ok();
        files
    }

    fn names(files: &[(String, Vec<u8>)]) -> Vec<&str> {
        files.iter().map(|f| f.0.as_str()).collect()
    }
    fn sorted(mut want: Vec<&str>) -> Vec<&str> {
        want.sort();
        want
    }

    #[test]
    fn a_pack_drops_only_repacked_stock_media() {
        assert_eq!(names(&packed(&[], false)), sorted(vec![ICON, LINE2, EVENTS, MODEL, STYLE, NEW, SKIN]));
    }

    #[test]
    fn a_swap_drops_bundled_media_but_keeps_edits_and_new_files() {
        assert_eq!(names(&packed(&[], true)), sorted(vec![MODEL, STYLE, NEW, SKIN]));
        let (card, line) = (image(40, true), clip(b"mine", b"x", -1, &mp3(8)));
        let files = packed(&[(CARD, card.clone()), (LINE, line.clone())], true);
        assert_eq!(names(&files), sorted(vec![CARD, LINE, MODEL, STYLE, NEW, SKIN]));
        assert!(files.contains(&(CARD.to_string(), card)) && files.contains(&(LINE.to_string(), line)));
    }
}
