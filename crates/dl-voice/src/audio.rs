//! Replacement audio: the user's sound as a stream the game plays, and a `.vsnd_c` made from the
//! clip it replaces, with every header field the sound compiler derives from the stream.

use std::path::Path;

use s2_sound::{mp3, stream_fields, EnvelopeFrom, Format, Loop, Replace, Sound, SoundInfo, Stream};

use crate::VoiceError;

/// Audio ready to go into a clip.
#[derive(Debug, Clone, PartialEq)]
pub struct Prepared {
    pub mp3: Vec<u8>,
    /// What the stream was encoded from (interleaved, at its rate); `None` when the stream is the user's own.
    pub samples: Option<Vec<f32>>,
    /// The user's file was an MP3 and is not kept as it is: decoded and encoded again.
    pub reencoded: bool,
}

fn err(e: impl std::fmt::Display) -> VoiceError {
    VoiceError(e.to_string())
}

/// 44.1 kHz Layer III frames and nothing else, with a VBR (`Xing`) tag frame and a LAME tag that gives the gapless length.
fn game_ready(b: &[u8]) -> bool {
    stream_fields(Stream::Mp3(b)).is_ok_and(|f| f.rate == dl_audio::GAME_RATE)
        && mp3::scan(b).ok().and_then(|l| l.tag).is_some_and(|t| t.vbr && t.lame.is_some())
}

/// The user's sound as the game's voice lines are: an MP3 already in that shape is kept byte for byte,
/// anything else (WAV, OGG, FLAC, M4A, other MP3s) is decoded and encoded again.
pub fn prepare(bytes: &[u8]) -> Result<Prepared, VoiceError> {
    let trimmed = mp3::trim_tags(bytes);
    if game_ready(trimmed) {
        return Ok(Prepared { mp3: trimmed.to_vec(), samples: None, reencoded: false });
    }
    let encoded = dl_audio::encode_mp3(&dl_audio::decode(bytes).map_err(err)?).map_err(err)?;
    Ok(Prepared { mp3: encoded.mp3, samples: Some(encoded.samples), reencoded: dl_audio::is_mp3(bytes) })
}

/// [`prepare`] for a file on disk.
pub fn load_audio(path: &Path) -> Result<Prepared, VoiceError> {
    let bytes = std::fs::read(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => VoiceError(format!("{}: this sound file is not there any more. Pick it again from where it is now.", path.display())),
        _ => VoiceError(format!("{}: {e}", path.display())),
    })?;
    prepare(&bytes)
}

/// A new `.vsnd_c` for the clip `donor`, playing `audio`. A looping donor loops the whole new audio.
pub fn mint_clip(donor: &[u8], audio: &Prepared) -> Result<(Vec<u8>, SoundInfo), VoiceError> {
    let template = |e: s2_sound::Error| VoiceError(format!("the clip being replaced cannot be used as a template: {e}"));
    let mut sound = Sound::parse(donor).map_err(template)?;
    let loops = if sound.info().map_err(template)?.loops() { Loop::Whole } else { Loop::OneShot };
    let envelope = audio.samples.as_deref().map_or(EnvelopeFrom::Auto, EnvelopeFrom::Samples);
    sound.replace_stream(Stream::Mp3(&audio.mp3), &Replace::new(loops).with_envelope(envelope)).map_err(err)?;
    let info = sound.info().map_err(err)?;
    Ok((sound.to_bytes().map_err(err)?, info))
}

/// About `seconds` of digital silence as MP3 (MPEG-1 Layer III, 44.1 kHz,
/// mono, 32 kbps). Every frame has empty side info, so it decodes to zeros;
/// no encoder is needed. At least one frame.
pub fn silent_mp3(seconds: f64) -> Vec<u8> {
    const FRAME_LEN: usize = 104; // 144 * 32000 / 44100, no padding
    let frames = ((seconds * 44100.0 / 1152.0).ceil() as usize).max(1);
    let mut out = Vec::with_capacity(frames * FRAME_LEN);
    for _ in 0..frames {
        let start = out.len();
        // sync + MPEG-1 + Layer III + no CRC | 32 kbps, 44.1 kHz | mono
        out.extend_from_slice(&[0xFF, 0xFB, 0x10, 0xC0]);
        out.resize(start + FRAME_LEN, 0);
    }
    out
}

/// A silent version of the clip `donor` (half a second), for muting a line.
pub fn mint_silent(donor: &[u8]) -> Result<Vec<u8>, VoiceError> {
    mint_clip(donor, &Prepared { mp3: silent_mp3(0.5), samples: None, reencoded: false }).map(|(b, _)| b)
}

/// The audio of a `.vsnd_c` as MP3 bytes, ready for an `<audio>` element: the stream the engine reads.
pub fn clip_mp3(vsnd_c: &[u8]) -> Result<Vec<u8>, VoiceError> {
    let sound = Sound::parse(vsnd_c).map_err(err)?;
    match sound.info().map_err(err)?.format {
        Format::Mp3 => Ok(sound.stream().to_vec()),
        f => Err(VoiceError(format!("the clip holds {} audio, not MP3", f.name()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdata::{clip, mp3, wav};
    use s2_kv3::{Path, WireType};

    fn wire(sound: &Sound, key: &str) -> WireType {
        sound.ctrl().get(&Path::root().key("m_vSound").key(key)).unwrap().ty
    }

    #[test]
    fn a_sound_file_that_is_gone_is_said_in_words() {
        let said = load_audio(std::path::Path::new("no/such.mp3")).err().unwrap().to_string();
        assert_eq!(said, "no/such.mp3: this sound file is not there any more. Pick it again from where it is now.");
    }

    #[test]
    fn a_wav_becomes_a_clip_with_the_compilers_header() {
        // A looping mono donor given half a second of stereo.
        let audio = prepare(&wav(44100, 2, 22050)).unwrap();
        let (bytes, info) = mint_clip(&clip(1, 1000, 10), &audio).unwrap();
        let sound = Sound::parse(&bytes).unwrap();
        assert_eq!(sound.to_bytes().unwrap(), bytes);
        assert_eq!(sound.stream(), &audio.mp3[..]);
        assert!(sound.check_stream().unwrap().issues.is_empty());
        assert_eq!((info.format, info.rate, info.channels, info.sample_count), (Format::Mp3, 44100, 2, 22050));
        assert_eq!(info.duration, f64::from((22050.0f64 / 44100.0) as f32));
        assert_eq!(wire(&sound, "m_nChannels"), WireType::UInt32);
        assert_eq!((info.loop_start, info.loop_end), (0, 0));
        let e = sound.envelope().unwrap().unwrap();
        assert_eq!(e.points.len(), 22050 / 2205);
        assert!(e.points.iter().any(|p| p.y > 0.0));
    }

    #[test]
    fn a_one_shot_stays_one_and_mono_is_stored_as_the_game_stores_it() {
        let audio = prepare(&wav(48000, 1, 4800)).unwrap();
        let (bytes, info) = mint_clip(&clip(2, 1000, -1), &audio).unwrap();
        assert_eq!((info.channels, info.sample_count, info.loop_start, info.loop_end), (1, 4410, -1, 0));
        assert_eq!(wire(&Sound::parse(&bytes).unwrap(), "m_nChannels"), WireType::Int64One);
    }

    #[test]
    fn a_game_ready_mp3_is_kept_byte_for_byte() {
        let mp3 = dl_audio::encode_mp3(&dl_audio::decode(&wav(44100, 1, 4410)).unwrap()).unwrap().mp3;
        let mut tagged = b"ID3\x03\x00\x00\x00\x00\x00\x05hello".to_vec();
        tagged.extend(&mp3);
        let p = prepare(&tagged).unwrap();
        assert_eq!((p.mp3.as_slice(), p.samples.as_ref()), (&mp3[..], None));
        let (bytes, info) = mint_clip(&clip(1, 100, -1), &p).unwrap();
        assert_eq!(info.sample_count, 4410);
        assert_eq!(Sound::parse(&bytes).unwrap().envelope().unwrap().unwrap().points.len(), 2);
        // Bytes before the first frame are not the game's shape: decoded and encoded again.
        let mut junk = vec![0xFF, 0, 1, 2];
        junk.extend(&mp3);
        let p = prepare(&junk).unwrap();
        assert!(p.samples.is_some() && p.mp3 != mp3 && p.reencoded);
        assert!(!prepare(&wav(44100, 1, 4410)).unwrap().reencoded);
    }

    #[test]
    fn only_a_vbr_44_1_khz_mp3_with_its_lame_tag_is_kept() {
        let kept = mp3(44100, false, true);
        let l = mp3::scan(&kept).unwrap();
        assert!(l.tag.as_ref().is_some_and(|t| t.vbr && t.lame.is_some()));
        assert_eq!(prepare(&kept).unwrap(), Prepared { mp3: kept.clone(), samples: None, reencoded: false });
        // No tag frame: no gapless length.
        let untagged = mp3(44100, false, false);
        assert!(mp3::scan(&untagged).unwrap().tag.is_none() && stream_fields(Stream::Mp3(&untagged)).is_ok());
        // 48 kHz: the game's clips are all 44.1 kHz.
        let high = mp3(48000, false, true);
        assert!(stream_fields(Stream::Mp3(&high)).is_ok_and(|f| f.rate == 48000));
        // Constant bitrate, an `Info` tag: no game clip has that shape.
        let constant = mp3(44100, true, true);
        assert!(mp3::scan(&constant).unwrap().tag.is_some_and(|t| !t.vbr && t.lame.is_some()));
        for (name, input) in [("untagged", untagged), ("48 kHz", high), ("constant", constant)] {
            let p = prepare(&input).unwrap();
            assert!(p.samples.is_some() && p.mp3 != input && p.reencoded, "{name}");
            assert_eq!(stream_fields(Stream::Mp3(&p.mp3)).unwrap().rate, 44100, "{name}");
            assert!(mp3::scan(&p.mp3).unwrap().tag.is_some_and(|t| t.vbr && t.lame.is_some_and(|l| l.crc_ok)), "{name}");
        }
    }

    #[test]
    fn a_clip_with_padding_before_its_stream_previews_replaces_and_mutes() {
        // The previous build's layout: the stream after padding, where the size field points.
        let (good, _) = mint_clip(&clip(1, 1000, -1), &prepare(&wav(44100, 1, 4410)).unwrap()).unwrap();
        let end = u32::from_le_bytes([good[0], good[1], good[2], good[3]]);
        let mut old = good[..end as usize].to_vec();
        old.extend([0; 4]);
        old.extend(&good[end as usize..]);
        old[..4].copy_from_slice(&(end + 4).to_le_bytes());
        assert_eq!(Sound::parse(&old).unwrap().stream_offset(), Some((end + 4, end as usize)));
        assert_eq!(clip_mp3(&old).unwrap(), clip_mp3(&good).unwrap());
        // What is written from it has the stream where the blocks end.
        let audio = prepare(&wav(48000, 2, 9600)).unwrap();
        let (replaced, info) = mint_clip(&old, &audio).unwrap();
        assert_eq!(replaced, mint_clip(&good, &audio).unwrap().0);
        assert_eq!((Sound::parse(&replaced).unwrap().stream_offset(), info.channels), (None, 2));
        let muted = mint_silent(&old).unwrap();
        assert_eq!(muted, mint_silent(&good).unwrap());
        assert_eq!(Sound::parse(&muted).unwrap().stream_offset(), None);
    }

    #[test]
    fn a_muted_clip_counts_every_frame_of_its_silence() {
        let bytes = mint_silent(&clip(1, 1000, -1)).unwrap();
        let info = Sound::parse(&bytes).unwrap().info().unwrap();
        assert_eq!((info.format, info.sample_count, info.loop_start), (Format::Mp3, 20 * 1152, -1));
        assert_eq!(clip_mp3(&bytes).unwrap(), silent_mp3(0.5));
    }

    #[test]
    fn silence_is_a_valid_mp3() {
        let l = mp3::scan(&silent_mp3(0.5)).unwrap();
        assert_eq!((l.first.rate, l.first.channels, l.frames, l.trailing, l.tag), (44100, 1, 20, 0, None));
        assert_eq!(mp3::scan(&silent_mp3(0.0)).unwrap().frames, 1);
    }

    #[test]
    fn what_cannot_be_read_is_refused() {
        assert!(prepare(b"RIFF....WAVEfmt ").is_err());
        assert!(prepare(&[]).is_err());
        let audio = prepare(&wav(44100, 1, 100)).unwrap();
        assert!(mint_clip(&[1, 2, 3], &audio).unwrap_err().0.starts_with("the clip being replaced cannot be used as a template"));
        assert_eq!(clip_mp3(&clip(1, 10, -1)).unwrap_err().0, "the clip holds PCM16 audio, not MP3");
    }
}
