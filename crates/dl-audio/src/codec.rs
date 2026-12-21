//! Decode (symphonia) and MP3 encode (LAME) in the shape of the game's voice lines.

use crate::{resample, AudioError, Pcm};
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

/// Decode MP3, WAV, OGG, FLAC or M4A bytes. The format is detected from the content.
pub fn decode(bytes: &[u8]) -> Result<Pcm, AudioError> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes.to_vec())), Default::default());
    let probed = symphonia::default::get_probe()
        .format(&Hint::new(), mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|_| dec_err("not a supported audio file (MP3, WAV, OGG, FLAC, M4A)"))?;
    let mut format = probed.format;
    let track = format.default_track().ok_or_else(|| dec_err("no audio track"))?.clone();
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
        let ch = spec.channels.count();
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
                c.push(*s);
            }
        }
    }

    if rate == 0 || data.is_empty() || data[0].is_empty() {
        return Err(dec_err("the file has no audio"));
    }
    Ok(Pcm { rate, data })
}

/// The rate of every voice line the game ships.
pub const GAME_RATE: u32 = 44100;

/// An MP3 and the samples it was made from.
#[derive(Debug, Clone, PartialEq)]
pub struct Encoded {
    pub mp3: Vec<u8>,
    /// What was encoded: channels interleaved, at [`GAME_RATE`], clipped to full scale.
    pub samples: Vec<f32>,
    pub channels: u32,
}

/// Encode as the game's voice lines are: VBR MP3 at 44.1 kHz, mono or stereo (more than two channels keep
/// the first two), with a LAME tag frame that gives the gapless length. Samples past full scale are clipped.
pub fn encode_mp3(pcm: &Pcm) -> Result<Encoded, AudioError> {
    use mp3lame_encoder::{Builder, DualPcm, FlushGap, MonoPcm, Quality, VbrMode};

    if pcm.is_empty() || pcm.channels() == 0 {
        return Err(AudioError::Invalid("nothing to encode".into()));
    }
    let owned;
    let pcm = if pcm.rate == GAME_RATE {
        pcm
    } else {
        owned = resample(pcm, GAME_RATE);
        &owned
    };
    let chans: Vec<Vec<f32>> = pcm.data.iter().take(2).map(|c| c.iter().map(|s| s.clamp(-1.0, 1.0)).collect()).collect();
    let stereo = chans.len() == 2;

    let mut b = Builder::new().ok_or_else(|| AudioError::Encode("LAME did not start".into()))?;
    b.set_num_channels(if stereo { 2 } else { 1 }).map_err(enc_err)?;
    b.set_sample_rate(GAME_RATE).map_err(enc_err)?;
    b.set_vbr_mode(VbrMode::Mtrh).map_err(enc_err)?;
    b.set_vbr_quality(Quality::NearBest).map_err(enc_err)?;
    b.set_quality(Quality::NearBest).map_err(enc_err)?;
    b.set_to_write_vbr_tag(true).map_err(enc_err)?;
    let mut enc = b.build().map_err(enc_err)?;

    let n = pcm.len();
    let mut out: Vec<u8> = Vec::new();
    // The encoder writes into spare capacity, so reserve what LAME says it may need.
    out.reserve(mp3lame_encoder::max_required_buffer_size(n));
    let written = if stereo {
        enc.encode(DualPcm { left: &chans[0], right: &chans[1] }, out.spare_capacity_mut())
    } else {
        enc.encode(MonoPcm(&chans[0]), out.spare_capacity_mut())
    }
    .map_err(enc_err)?;
    // SAFETY: the encoder reports how many bytes of the spare capacity it initialised.
    unsafe { out.set_len(out.len() + written) };

    out.reserve(7200); // LAME's documented minimum for the final flush
    let written = enc.flush::<FlushGap>(out.spare_capacity_mut()).map_err(enc_err)?;
    unsafe { out.set_len(out.len() + written) };

    // The first frame was written empty; the tag that fills it is known only after the flush.
    let mut tag = Vec::with_capacity(enc.lame_tag_size());
    let len = enc.lame_tag_encode_to_vec(&mut tag).ok_or_else(|| AudioError::Encode("LAME wrote no tag frame".into()))?.get();
    out.get_mut(..len).ok_or_else(|| AudioError::Encode("the tag frame is longer than the stream".into()))?.copy_from_slice(&tag);
    let samples = if stereo { chans[0].iter().zip(&chans[1]).flat_map(|(l, r)| [*l, *r]).collect() } else { chans[0].clone() };
    Ok(Encoded { mp3: out, samples, channels: chans.len() as u32 })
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
    fn mp3_round_trip_keeps_channels_and_length_at_the_games_rate() {
        for (rate, ch) in [(44100u32, 1usize), (48000, 2), (22050, 1)] {
            let p = tone(rate, ch, 0.7);
            let mp3 = encode_mp3(&p).unwrap().mp3;
            assert!(mp3.len() > 500);
            let back = decode(&mp3).unwrap();
            assert_eq!((back.rate, back.channels()), (44100, ch));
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
            assert_eq!((l.first.rate, l.first.channels as usize, lame.delay, e.channels as usize), (44100, ch, 576, ch));
            assert_eq!(tag.frames, Some(l.audio_frames()));
            assert_eq!(e.samples.len() as u64, l.gapless_samples() * ch as u64, "{rate}");
        }
    }

    #[test]
    fn odd_sample_rate_is_resampled_for_mp3() {
        let mp3 = encode_mp3(&tone(10000, 1, 0.5)).unwrap().mp3;
        let back = decode(&mp3).unwrap();
        assert_eq!(back.rate, 44100);
        assert!((back.duration() - 0.5).abs() < 0.15);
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
