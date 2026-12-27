use s2_resource::{FourCC, Resource};
use s2_sound::Sound;
use s2_vpk::{VpkArchive, VpkEntry};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Image,
    Voice,
    Style,
}

/// Called only for a file with a counterpart at the same game path.
pub fn skip(game: &VpkArchive, entry: VpkEntry<'_>, data: &[u8], omit_bundled: bool) -> bool {
    let (path, p) = (entry.path(), &dl_data::newest().paths);
    let voice = path.starts_with(p.voice.sounds.as_str()) && path.ends_with(".vsnd_c");
    let kind = if path.starts_with(p.panorama.images.as_str()) && path.ends_with(".vtex_c") {
        Some(Kind::Image)
    } else if voice {
        Some(Kind::Voice)
    } else if path.starts_with(p.panorama.styles.as_str()) && path.ends_with(".vcss_c") {
        Some(Kind::Style) // a style the mod changed always stays in
    } else {
        None
    };
    if omit_bundled && (path.starts_with(p.panorama.images.as_str()) || voice || (path.starts_with(p.voice.events.as_str()) && path.ends_with(".vsndevts_c"))) {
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
        Kind::Image => Some(FourCC::DATA),
        Kind::Voice => Some(FourCC::CTRL),
        Kind::Style => None,
    };
    let count = |r: &Resource| r.blocks().iter().filter(|v| v.kind == payload.unwrap_or(FourCC::DATA)).count();
    let other = |kind: FourCC| Some(kind) != payload && kind != FourCC::RED2 && kind != FourCC::REDI && (kind != FourCC::SRMA || payload.is_some());
    if a.get(4..8)? != b.get(4..8)? || count(&x) != 1 || count(&y) != 1 {
        return Some(false);
    }
    let mut right = y.blocks().iter().enumerate().filter(|(_, v)| other(v.kind));
    for (i, block) in x.blocks().iter().enumerate().filter(|(_, v)| other(v.kind)) {
        let (j, second) = right.next()?;
        if block.kind != second.kind || x.block(i)? != y.block(j)? {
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
    if s2_kv3::decode(x.find(payload)?.1).ok()?.to_value() != s2_kv3::decode(y.find(payload)?.1).ok()?.to_value() {
        return Some(false);
    }
    // The stream from the size field on, as the engine reads it.
    Some(Sound::parse(a).ok()?.stream() == Sound::parse(b).ok()?.stream())
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2_kv3::{Compression, Document, Guid, Header, Node, Value, Version};
    use s2_vpk::{write_vpk, Layers};
    use std::collections::BTreeMap;

    /// A resource file of the version sounds have: the blocks, then `tail`.
    fn resource(blocks: &[([u8; 4], &[u8])], tail: &[u8]) -> Vec<u8> {
        let mut out = s2_resource::ResourceBuf::new(5);
        for (kind, data) in blocks {
            out.push(FourCC(*kind), *data).unwrap();
        }
        out.set_tail(tail);
        out.encode()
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
            Value::Object(vec![("m_nLoopStart".into(), Value::Int(loop_start)), ("m_nStreamingSize".into(), Value::UInt(audio.len() as u64))]),
        )]);
        let header = Header { version: Version::V4, format: Guid([7; 16]), compression: Compression::None, dict_id: 0 };
        let ctrl = Document::new(header, Node::from_value(&ctrl, Version::V4).unwrap()).encode().unwrap();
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
        PngEncoder::new_with_quality(&mut png, level, FilterType::NoFilter).write_image(&pixels, 32, 32, image::ExtendedColorType::Rgba8).unwrap();
        s2_texture::png_texture_from(&png, s2_texture::Flags(0)).unwrap()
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

    #[test]
    fn a_clip_whose_stream_is_not_at_the_size_field_is_not_stock() {
        let stock = clip(b"valve", b"x", -1, &mp3(0));
        // The same blocks and settings with bytes before the stream: the engine plays them too.
        let mut moved = stock.clone();
        let at = stock.len() - mp3(0).len();
        moved.splice(at..at, [0u8; 7]);
        assert_eq!(equivalent(&stock, &moved, Kind::Voice), Some(false));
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
        let game = write(
            "game_dir.vpk",
            vec![
                (CARD, image(255, true)),
                (ICON, image(255, true)),
                (LINE, clip(b"valve", b"x", -1, &mp3(0))),
                (LINE2, clip(b"valve", b"x", -1, &mp3(0))),
                (EVENTS, b"game events".to_vec()),
                (MODEL, b"game model".to_vec()),
                (STYLE, style(b"valve", b".a{}")),
                (STYLE2, style(b"valve", b".a{}")),
                (SKIN, image(255, true)),
            ],
        );
        let top = write(
            "mod_dir.vpk",
            vec![
                (CARD, image(255, false)),                 // repacked, same picture
                (ICON, image(9, false)),                   // another picture
                (LINE, clip(b"tool", b"x", -1, &mp3(0))),  // repacked, same audio
                (LINE2, clip(b"tool", b"x", -1, &mp3(5))), // another line
                (EVENTS, b"mod events".to_vec()),
                (MODEL, b"mod model".to_vec()),
                (STYLE, style(b"tool", b".b{}")),  // changed by the mod
                (STYLE2, style(b"tool", b".a{}")), // only compiled again
                (NEW, image(255, false)),          // no such file in the game
                (SKIN, image(255, false)),         // not a UI image
            ],
        );
        let edits: BTreeMap<String, Vec<u8>> = edits.iter().map(|(p, d)| (p.to_string(), d.clone())).collect();
        let out = root.join("out_dir.vpk");
        super::super::write_pack(&(), &out, &Layers::new(top, Some(game)), edits, false, omit).unwrap();
        let back = VpkArchive::open(&out).unwrap();
        let mut files: Vec<_> = back.entries().iter().map(|e| (e.path().to_owned(), back.read_verified(e).unwrap())).collect();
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
