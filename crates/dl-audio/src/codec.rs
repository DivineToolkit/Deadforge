//! Decode, and MP3 encode in the shape of the game's voice lines.

use crate::{check_length, check_rate, finite, resample, AudioError, Pcm};
#[cfg(test)]
use crate::{MAX_RATE, MAX_SECONDS, MIN_RATE};
use std::io::Cursor;

use symphonia::core::{
    audio::SampleBuffer, codecs::DecoderOptions, errors::Error as SymErr, formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint,
};

fn dec_err(m: impl std::fmt::Display) -> AudioError {
    AudioError::Decode(m.to_string())
}
fn enc_err(m: impl std::fmt::Debug) -> AudioError {
    AudioError::Encode(format!("{m:?}"))
}

/// A panic in the decoder becomes an error.
fn contained(f: impl FnOnce() -> Result<Pcm, AudioError>) -> Result<Pcm, AudioError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err(dec_err("the decoder failed on this file")))
}

fn word(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
}

/// The WAV header fields the decoder trusts: channels, rate and the data size.
fn check_wav(b: &[u8]) -> Result<(), AudioError> {
    if b.get(..4) != Some(b"RIFF") || b.get(8..12) != Some(b"WAVE") {
        return Ok(());
    }
    let mut at = 12;
    while let (Some(id), Some(size)) = (b.get(at..at + 4), word(b, at + 4)) {
        let body = at + 8;
        match id {
            b"fmt " => {
                let channels = b.get(body + 2..body + 4).map_or(0, |c| u16::from_le_bytes([c[0], c[1]]));
                if channels == 0 {
                    return Err(dec_err("the file has no channels"));
                }
                check_rate(word(b, body + 4).unwrap_or(0))?;
            }
            b"data" => {
                if size as usize > b.len() - body {
                    return Err(dec_err(format!("the file is cut short: its audio data claims {size} bytes, {} are there", b.len() - body)));
                }
                return Ok(());
            }
            _ => {}
        }
        at = body + size as usize + (size as usize & 1);
    }
    Ok(())
}

/// Decode MP3, WAV, OGG, FLAC or M4A bytes. The format is detected from the content.
pub fn decode(bytes: &[u8]) -> Result<Pcm, AudioError> {
    check_wav(bytes)?;
    contained(|| decode_any(bytes))
}

/// Whether the decoder reads `bytes` as MP3.
pub fn is_mp3(bytes: &[u8]) -> bool {
    use symphonia::core::codecs::CODEC_TYPE_MP3;
    let probe = || {
        let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes.to_vec())), Default::default());
        let probed = symphonia::default::get_probe().format(&Hint::new(), mss, &FormatOptions::default(), &MetadataOptions::default()).ok()?;
        probed.format.default_track().map(|t| t.codec_params.codec == CODEC_TYPE_MP3)
    };
    check_wav(bytes).is_ok() && std::panic::catch_unwind(probe).ok().flatten().unwrap_or(false)
}

#[cfg(test)]
thread_local! {
    /// Makes the decoder panic on this thread.
    static PANIC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn decode_any(bytes: &[u8]) -> Result<Pcm, AudioError> {
    #[cfg(test)]
    if PANIC.get() {
        panic!("inside");
    }
    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes.to_vec())), Default::default());
    let probed = symphonia::default::get_probe()
        .format(&Hint::new(), mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|_| dec_err("not a supported audio file (MP3, WAV, OGG, FLAC, M4A)"))?;
    let mut format = probed.format;
    let track = format.default_track().ok_or_else(|| dec_err("no audio track"))?.clone();
    if let Some(rate) = track.codec_params.sample_rate {
        check_rate(rate)?;
    }
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(dec_err)?;

    let mut rate = track.codec_params.sample_rate.unwrap_or(0);
    let mut data: Vec<Vec<f32>> = Vec::new();
    let mut scratch: Option<SampleBuffer<f32>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymErr::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymErr::ResetRequired) => break,
            Err(e) => return Err(dec_err(e)),
        };
        if packet.track_id() != track.id {
            continue;
        }
        let buf = match decoder.decode(&packet) {
            Ok(b) => b,
            Err(SymErr::DecodeError(_)) => continue, // skip a damaged frame
            Err(e) => return Err(dec_err(e)),
        };
        let spec = *buf.spec();
        rate = spec.rate;
        check_rate(rate)?;
        let ch = spec.channels.count();
        if ch == 0 {
            return Err(dec_err("the file has no channels"));
        }
        if data.is_empty() {
            data = vec![Vec::new(); ch];
        }
        if ch != data.len() {
            return Err(dec_err("channel layout changed mid-file"));
        }
        let sb = scratch.get_or_insert_with(|| SampleBuffer::new(buf.capacity() as u64, spec));
        sb.copy_interleaved_ref(buf);
        for frame in sb.samples().chunks_exact(ch) {
            for (c, s) in data.iter_mut().zip(frame) {
                c.push(finite(*s));
            }
        }
        check_length(data[0].len(), rate)?;
    }

    if rate == 0 || data.is_empty() || data[0].is_empty() {
        return Err(dec_err("the file has no audio"));
    }
    Ok(Pcm { rate, data })
}

/// The highest rate the sound compiler encodes, and the rate of every voice line the game ships.
pub const GAME_RATE: u32 = 44100;

/// Rates an MP3 frame carries, up to [`GAME_RATE`].
const MP3_RATES: [u32; 8] = [8000, 11025, 12000, 16000, 22050, 24000, 32000, 44100];

/// The compiler does not clip; this generous bound only keeps runaway values from the encoder.
const HEADROOM: f32 = 8.0;

/// An MP3 and the samples it was made from.
#[derive(Debug, Clone, PartialEq)]
pub struct Encoded {
    pub mp3: Vec<u8>,
    /// What was encoded: channels interleaved, at the stream's rate. Of a resampled source, a plain
    /// interpolation that is good for measuring loudness and not for hearing.
    pub samples: Vec<f32>,
    pub channels: u32,
}

/// The rate the compiler encodes a source at: its own, at most [`GAME_RATE`]; a rate MP3 cannot carry becomes
/// [`GAME_RATE`] (the compiler refuses it).
fn encode_rate(rate: u32) -> u32 {
    let r = rate.min(GAME_RATE);
    if MP3_RATES.contains(&r) {
        r
    } else {
        GAME_RATE
    }
}

/// The tag names the rate the encoder was fed; the compiler's lines name the rate they are encoded at.
fn name_source_rate(frame: &mut [u8], rate: u32) {
    let Some(tag) = frame.windows(4).position(|w| w == b"Xing").map(|at| at + 120) else { return };
    let Some(lame) = frame.get_mut(tag..tag + 36) else { return };
    lame[24] = lame[24] & 0x3f | u8::from(rate > 32_000) << 6;
    // CRC-16 of everything before it in the frame.
    let crc = frame[..tag + 34].iter().fold(0u16, |crc, b| (0..8).fold(crc ^ u16::from(*b), |c, _| (c >> 1) ^ (0xa001 * (c & 1))));
    frame[tag + 34..tag + 36].copy_from_slice(&crc.to_be_bytes());
}

/// Encode as the sound compiler encodes a voice line: VBR MP3 at quality 5 with a 128 kbps minimum and a 320 kbps
/// maximum, mono or joint stereo (more than two channels keep the first two), at the source's rate up to 44.1 kHz,
/// with a LAME tag frame that gives the gapless length.
pub fn encode_mp3(pcm: &Pcm) -> Result<Encoded, AudioError> {
    use mp3lame_encoder::{ffi, Bitrate, Builder, DualPcm, FlushGap, Mode, MonoPcm, Quality, VbrMode};

    if pcm.is_empty() || pcm.channels() == 0 {
        return Err(AudioError::Invalid("nothing to encode".into()));
    }
    check_rate(pcm.rate)?;
    check_length(pcm.len(), pcm.rate)?;
    let rate = encode_rate(pcm.rate);
    let clean = |p: &Pcm| -> Vec<Vec<f32>> { p.data.iter().take(2).map(|c| c.iter().map(|s| finite(*s).clamp(-HEADROOM, HEADROOM)).collect()).collect() };
    let chans = clean(pcm);
    let stereo = chans.len() == 2;

    let mut b = Builder::new().ok_or_else(|| AudioError::Encode("the encoder did not start".into()))?;
    b.set_num_channels(if stereo { 2 } else { 1 }).map_err(enc_err)?;
    // The encoder resamples what it is fed, with its own band-limiting filter.
    b.set_sample_rate(pcm.rate).map_err(enc_err)?;
    b.set_output_sample_rate(std::num::NonZeroU32::new(rate)).map_err(enc_err)?;
    b.set_mode(if stereo { Mode::JointStereo } else { Mode::Mono }).map_err(enc_err)?;
    b.set_vbr_mode(VbrMode::Mtrh).map_err(enc_err)?;
    b.set_vbr_quality(Quality::Good).map_err(enc_err)?;
    b.set_brate(Bitrate::Kbps128).map_err(enc_err)?;
    b.set_to_write_vbr_tag(true).map_err(enc_err)?;
    // SAFETY: the builder's own settings, set before it is built; each call only stores a value.
    let set = unsafe {
        let lame = b.as_ptr();
        [
            ffi::lame_set_VBR_min_bitrate_kbps(lame, 128),
            ffi::lame_set_VBR_max_bitrate_kbps(lame, 320),
            ffi::lame_set_original(lame, 1),
            ffi::lame_set_error_protection(lame, 0),
            ffi::lame_set_extension(lame, 0),
            ffi::lame_set_strict_ISO(lame, 0),
        ]
    };
    if let Some(code) = set.into_iter().find(|c| *c < 0) {
        return Err(AudioError::Encode(format!("the encoder refused a setting ({code})")));
    }
    let mut enc = b.build().map_err(enc_err)?;
    // The compiler feeds full scale as 32768, this input as 32767.
    let fed: Vec<Vec<f32>> = chans.iter().map(|c| c.iter().map(|s| s * (32768.0 / 32767.0)).collect()).collect();

    // Room for the samples that go in or those that come out, whichever are more.
    let n = pcm.len().max((pcm.len() as u64 * u64::from(rate) / u64::from(pcm.rate)) as usize + 1);
    // The encoder writes into spare capacity, so reserve what it says it may need.
    let mut out: Vec<u8> = Vec::with_capacity(mp3lame_encoder::max_required_buffer_size(n));
    let written = if stereo {
        enc.encode(DualPcm { left: &fed[0], right: &fed[1] }, out.spare_capacity_mut())
    } else {
        enc.encode(MonoPcm(&fed[0]), out.spare_capacity_mut())
    }
    .map_err(enc_err)?;
    // SAFETY: the encoder reports how many bytes of the spare capacity it initialised.
    unsafe { out.set_len(out.len() + written) };

    out.reserve(7200); // the encoder's documented minimum for the final flush
    let written = enc.flush::<FlushGap>(out.spare_capacity_mut()).map_err(enc_err)?;
    unsafe { out.set_len(out.len() + written) };

    // The first frame was written empty; the tag that fills it is known only after the flush.
    let mut tag = Vec::with_capacity(enc.lame_tag_size());
    let len = enc.lame_tag_encode_to_vec(&mut tag).ok_or_else(|| AudioError::Encode("the encoder wrote no tag frame".into()))?.get();
    let first = out.get_mut(..len).ok_or_else(|| AudioError::Encode("the tag frame is longer than the stream".into()))?;
    first.copy_from_slice(&tag);
    if pcm.rate != rate {
        name_source_rate(first, rate);
    }
    let kept = if pcm.rate == rate { chans } else { clean(&resample(pcm, rate)?) };
    let samples = if stereo { kept[0].iter().zip(&kept[1]).flat_map(|(l, r)| [*l, *r]).collect() } else { kept[0].clone() };
    Ok(Encoded { mp3: out, samples, channels: if stereo { 2 } else { 1 } })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{apply_all, Op};

    fn tone(rate: u32, ch: usize, secs: f64) -> Pcm {
        let n = (rate as f64 * secs) as usize;
        let t: Vec<f32> = (0..n).map(|i| 0.4 * (i as f32 * 0.05).sin()).collect();
        Pcm { rate, data: vec![t; ch] }
    }

    fn wav16(rate: u32, ch: u16, samples: &[i16]) -> Vec<u8> {
        let bytes = (samples.len() * 2) as u32;
        let mut w = Vec::new();
        w.extend(b"RIFF");
        w.extend((36 + bytes).to_le_bytes());
        w.extend(b"WAVEfmt ");
        w.extend(16u32.to_le_bytes());
        w.extend(1u16.to_le_bytes());
        w.extend(ch.to_le_bytes());
        w.extend(rate.to_le_bytes());
        w.extend((rate * ch as u32 * 2).to_le_bytes());
        w.extend((ch * 2).to_le_bytes());
        w.extend(16u16.to_le_bytes());
        w.extend(b"data");
        w.extend(bytes.to_le_bytes());
        for s in samples {
            w.extend(s.to_le_bytes());
        }
        w
    }

    /// A WAV of format `tag` (1 PCM, 3 float) whose data size field says `declared`.
    fn wav_raw(tag: u16, ch: u16, rate: u32, bits: u16, data: &[u8], declared: u32) -> Vec<u8> {
        let mut w = Vec::new();
        w.extend(b"RIFF");
        w.extend((36 + data.len() as u32).to_le_bytes());
        w.extend(b"WAVEfmt ");
        w.extend(16u32.to_le_bytes());
        w.extend(tag.to_le_bytes());
        w.extend(ch.to_le_bytes());
        w.extend(rate.to_le_bytes());
        w.extend(rate.wrapping_mul(u32::from(ch) * u32::from(bits / 8)).to_le_bytes());
        w.extend((ch * bits / 8).to_le_bytes());
        w.extend(bits.to_le_bytes());
        w.extend(b"data");
        w.extend(declared.to_le_bytes());
        w.extend(data);
        w
    }

    fn wav_f32(rate: u32, samples: &[f32]) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        wav_raw(3, 1, rate, 32, &data, data.len() as u32)
    }

    fn pcm16(n: usize, ch: u16) -> Vec<u8> {
        (0..n * ch as usize).flat_map(|i| (((i as f32 * 0.1).sin() * 8000.0) as i16).to_le_bytes()).collect()
    }

    #[test]
    fn samples_that_are_not_numbers_become_silence() {
        let mut s: Vec<f32> = (0..4410).map(|i| 0.3 * (i as f32 * 0.05).sin()).collect();
        s[100..103].copy_from_slice(&[f32::NAN, f32::INFINITY, f32::NEG_INFINITY]);
        let p = decode(&wav_f32(44100, &s)).unwrap();
        assert_eq!(&p.data[0][100..103], &[0.0, 0.0, 0.0]);
        assert!(p.data[0].iter().all(|x| x.is_finite()));
        assert!(encode_mp3(&p).unwrap().samples.iter().all(|x| x.is_finite()));
        // Straight to the encoder, through the resampler and not.
        for rate in [44100, 48000] {
            let e = encode_mp3(&Pcm { rate, data: vec![s.clone(), vec![f32::NAN; s.len()]] }).unwrap();
            assert!(e.samples.iter().all(|x| x.is_finite()) && e.channels == 2, "{rate}");
        }
        let r = resample(&Pcm { rate: 48000, data: vec![s.clone()] }, GAME_RATE).unwrap();
        assert!(r.data[0].iter().all(|x| x.is_finite()));
    }

    #[test]
    fn a_rate_no_audio_file_has_is_refused_before_decoding() {
        for rate in [0, 1, 4410, 1_000_000, u32::MAX] {
            let e = decode(&wav_raw(1, 1, rate, 16, &pcm16(4410, 1), 8820)).unwrap_err().to_string();
            assert!(e.contains("sample rate"), "{rate}: {e}");
        }
        for rate in [MIN_RATE, MAX_RATE] {
            assert_eq!(decode(&wav_raw(1, 1, rate, 16, &pcm16(4410, 1), 8820)).unwrap().rate, rate);
        }
        let low = Pcm { rate: 1, data: vec![vec![0.1; 4410]] };
        assert!(resample(&low, GAME_RATE).is_err() && encode_mp3(&low).is_err());
        assert!(resample(&Pcm { rate: 48000, data: vec![vec![0.1; 10]] }, 0).is_err());
    }

    #[test]
    fn no_channels_or_no_frames_is_refused() {
        assert!(decode(&wav_raw(1, 0, 44100, 16, &pcm16(100, 1), 200)).unwrap_err().to_string().contains("channels"));
        assert!(decode(&wav_raw(1, 1, 44100, 16, &[], 0)).unwrap_err().to_string().contains("no audio"));
        assert!(encode_mp3(&Pcm { rate: 44100, data: vec![] }).is_err());
    }

    #[test]
    fn more_than_two_channels_keep_the_first_two() {
        let p = decode(&wav_raw(1, 6, 48000, 16, &pcm16(4800, 6), 4800 * 12)).unwrap();
        assert_eq!((p.channels(), p.len()), (6, 4800));
        assert_eq!(encode_mp3(&p).unwrap().channels, 2);
    }

    #[test]
    fn a_declared_length_past_the_data_is_refused() {
        for declared in [8822, 1 << 30, u32::MAX] {
            let e = decode(&wav_raw(1, 1, 44100, 16, &pcm16(4410, 1), declared)).unwrap_err().to_string();
            assert!(e.contains("cut short"), "{declared}: {e}");
        }
        assert_eq!(decode(&wav_raw(1, 1, 44100, 16, &pcm16(4410, 1), 8820)).unwrap().len(), 4410);
    }

    #[test]
    fn audio_longer_than_the_limit_is_refused() {
        let n = MIN_RATE as usize * (MAX_SECONDS as usize + 1);
        let e = decode(&wav_raw(1, 1, MIN_RATE, 8, &vec![128u8; n], n as u32)).unwrap_err().to_string();
        assert!(e.contains("minutes"), "{e}");
        let long = Pcm { rate: MIN_RATE, data: vec![vec![0.0; n]] };
        assert!(encode_mp3(&long).unwrap_err().to_string().contains("minutes"));
        let at_limit = MIN_RATE as usize * MAX_SECONDS as usize;
        assert!(decode(&wav_raw(1, 1, MIN_RATE, 8, &vec![128u8; at_limit], at_limit as u32)).is_ok());
    }

    #[test]
    fn a_panic_in_the_decoder_is_an_error() {
        let wav = wav16(44100, 1, &[0; 4410]);
        assert!(decode(&wav).is_ok());
        PANIC.set(true);
        let e = decode(&wav);
        PANIC.set(false);
        let e = e.unwrap_err();
        assert!(e.to_string().contains("could not read"), "{e}");
    }

    #[test]
    fn decodes_a_wav() {
        let samples: Vec<i16> = (0..4410).map(|i| ((i as f32 * 0.1).sin() * 12000.0) as i16).collect();
        let p = decode(&wav16(44100, 1, &samples)).unwrap();
        assert_eq!((p.rate, p.channels(), p.len()), (44100, 1, 4410));
        assert!((p.data[0][10] - samples[10] as f32 / 32768.0).abs() < 1e-3);
    }

    #[test]
    fn garbage_is_an_error_not_a_panic() {
        assert!(decode(&[1, 2, 3, 4, 5, 6, 7, 8]).is_err());
        assert!(decode(&[]).is_err());
    }

    #[test]
    fn mp3_round_trip_keeps_channels_and_length_at_most_at_the_games_rate() {
        for (rate, ch) in [(44100u32, 1usize), (48000, 2), (22050, 1)] {
            let p = tone(rate, ch, 0.7);
            let mp3 = encode_mp3(&p).unwrap().mp3;
            assert!(mp3.len() > 500);
            let back = decode(&mp3).unwrap();
            assert_eq!((back.rate, back.channels()), (rate.min(44100), ch));
            assert!((back.duration() - 0.7).abs() < 0.15, "{rate}: {}", back.duration());
        }
    }

    #[test]
    fn the_mp3_has_the_shape_of_the_games() {
        for (rate, ch) in [(44100u32, 1usize), (48000, 2), (22050, 1)] {
            let e = encode_mp3(&tone(rate, ch, 0.7)).unwrap();
            let l = s2_sound::mp3::scan(&e.mp3).unwrap();
            let tag = l.tag.clone().unwrap();
            let lame = tag.lame.clone().unwrap();
            assert!(tag.vbr && lame.crc_ok && l.uniform && l.trailing == 0, "{rate}");
            assert_eq!((l.first.rate, l.first.channels as usize, lame.delay, e.channels as usize), (rate.min(44100), ch, 576, ch));
            assert_eq!(tag.frames, Some(l.audio_frames()));
            assert_eq!(e.samples.len() as u64, l.gapless_samples() * ch as u64, "{rate}");
        }
    }

    /// The tag frame's VBR method, quality, low-pass (Hz), minimum bitrate, stereo mode, source rate and preset.
    type Tag = (u8, u32, u32, u8, u8, u8, u16);

    /// What the compiler's settings decide, read from a stream: the tag; whether every frame has the compiler's header
    /// flags (no CRC, not private, not copyrighted, original, no emphasis); and whether every audio frame keeps the
    /// 128 kbps minimum but for silence (32 kbps).
    fn compiled_as(mp3: &[u8]) -> (Tag, bool, bool) {
        use s2_sound::mp3::FrameHeader;
        let first = FrameHeader::parse(mp3).unwrap();
        let frame = &mp3[..first.len];
        let at = frame.windows(4).position(|w| w == b"Xing").unwrap();
        let flags = u32::from_be_bytes(frame[at + 4..at + 8].try_into().unwrap());
        assert_eq!(flags & 15, 15);
        let quality = u32::from_be_bytes(frame[at + 116..at + 120].try_into().unwrap());
        let l = &frame[at + 120..at + 156];
        let tag = (l[9] & 15, quality, u32::from(l[10]) * 100, l[20], (l[24] >> 2) & 7, l[24] >> 6, u16::from_be_bytes([l[26], l[27]]) & 0x7ff);
        let (mut at, mut flags, mut floor) = (0, true, true);
        while let Some(h) = mp3.get(at..).and_then(FrameHeader::parse) {
            flags &= !h.crc && mp3[at + 2] & 1 == 0 && mp3[at + 3] & 15 == 4;
            floor &= at == 0 || h.bitrate == 32 || h.bitrate >= 128;
            at += h.len;
        }
        (tag, flags, floor)
    }

    #[test]
    fn the_mp3_is_encoded_as_the_compiler_encodes_a_voice_line() {
        // Read from the game's voice lines: VBR method 4, quality 50, 17 kHz low-pass, 128 kbps minimum, mono 0 or
        // joint stereo 3, source 44.1 kHz (1), preset 450.
        for (ch, mode) in [(1usize, 0u8), (2, 3)] {
            let e = encode_mp3(&tone(48000, ch, 0.7)).unwrap();
            assert_eq!(compiled_as(&e.mp3), ((4, 50, 17000, 128, mode, 1, 450), true, true), "{ch} channels");
        }
        // The compiler encodes a source at its own rate up to 44.1 kHz.
        let e = encode_mp3(&tone(22050, 1, 0.7)).unwrap();
        let l = s2_sound::mp3::scan(&e.mp3).unwrap();
        assert_eq!((l.first.rate, e.samples.len() as u64), (22050, l.gapless_samples()));
    }

    #[test]
    fn a_sample_past_full_scale_is_kept_and_a_huge_one_does_not_stop_the_encoder() {
        let s: Vec<f32> = (0..4410).map(|i| if i % 7 == 0 { 1.5 } else { 0.1 }).collect();
        assert_eq!(encode_mp3(&Pcm { rate: 44100, data: vec![s] }).unwrap().samples[0], 1.5);
        for v in [1e10, f32::MAX, -f32::MAX] {
            let s: Vec<f32> = (0..4410).map(|i| if i % 7 == 0 { v } else { 0.1 }).collect();
            assert!(encode_mp3(&Pcm { rate: 44100, data: vec![s.clone(), s] }).is_ok(), "{v}");
        }
    }

    #[test]
    fn odd_sample_rate_is_resampled_for_mp3() {
        let mp3 = encode_mp3(&tone(10000, 1, 0.5)).unwrap().mp3;
        let back = decode(&mp3).unwrap();
        assert_eq!(back.rate, 44100);
        assert!((back.duration() - 0.5).abs() < 0.15);
    }

    /// 30 kHz cannot be carried at 44.1 kHz; interpolating between samples turns it into a tone at 14.1 kHz.
    #[test]
    fn a_high_rate_source_does_not_fold_back_into_what_is_heard() {
        let heard = |hz: f32| {
            let data = (0..96_000).map(|i| 0.5 * (std::f32::consts::TAU * hz * i as f32 / 96_000.0).sin()).collect();
            let out = decode(&encode_mp3(&Pcm { rate: 96_000, data: vec![data] }).unwrap().mp3).unwrap();
            assert_eq!(out.rate, 44_100);
            assert!(out.len().abs_diff(44_100) < 2400, "{hz}: {} frames", out.len());
            let middle = &out.data[0][4410..39_690];
            (middle.iter().map(|x| x * x).sum::<f32>() / middle.len() as f32).sqrt()
        };
        let (low, high) = (heard(1_000.0), heard(30_000.0));
        assert!(low > 0.3 && high < 0.01, "1 kHz {low}, 30 kHz {high}");
    }

    #[test]
    fn edit_chain_then_encode() {
        let mut p = tone(44100, 2, 1.0);
        apply_all(
            &mut p,
            &[
                Op::Trim { start: 0.1, end: 0.9 },
                Op::FadeOut { secs: 0.1 },
                Op::Radio,
                Op::Echo { delay_ms: 150.0, feedback: 0.3, mix: 0.4 },
                Op::Normalize { peak_db: -1.0 },
            ],
        )
        .unwrap();
        let back = decode(&encode_mp3(&p).unwrap().mp3).unwrap();
        assert!(back.duration() > 0.8);
    }
}
