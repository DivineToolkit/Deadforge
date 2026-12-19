//! Replacement audio: read a user's sound file, make it an MP3 the game can
//! stream, and mint a `.vsnd_c` from it by patching the clip being replaced.

use std::path::Path;
use std::process::Command;

use crate::VoiceError;

/// What we need to know about an MP3 stream.
#[derive(Debug, Clone, PartialEq)]
pub struct Mp3Info {
    pub rate: u32,
    pub channels: u32,
    /// Total PCM samples (per channel).
    pub samples: u32,
    pub duration: f64,
    /// Byte range of the audio frames: tags before and after are dropped.
    pub start: usize,
    pub end: usize,
}

struct Frame {
    len: usize,
    rate: u32,
    channels: u32,
    samples: u32,
}

const BITRATES_V1: [u32; 15] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
const BITRATES_V2: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];

/// Parse an MPEG audio Layer III frame header at the start of `d`.
fn frame_at(d: &[u8]) -> Option<Frame> {
    let h = d.get(..4)?;
    if h[0] != 0xFF || h[1] & 0xE0 != 0xE0 {
        return None;
    }
    let version = (h[1] >> 3) & 3; // 0 = 2.5, 2 = 2, 3 = 1
    if version == 1 || (h[1] >> 1) & 3 != 1 {
        return None; // reserved version, or not Layer III
    }
    let br_idx = (h[2] >> 4) as usize;
    let sr_idx = ((h[2] >> 2) & 3) as usize;
    if br_idx == 0 || br_idx == 15 || sr_idx == 3 {
        return None; // free-format / bad bitrate, bad sample rate
    }
    let v1 = version == 3;
    let rate = match (version, sr_idx) {
        (3, i) => [44100, 48000, 32000][i],
        (2, i) => [22050, 24000, 16000][i],
        (_, i) => [11025, 12000, 8000][i],
    };
    let kbps = if v1 { BITRATES_V1[br_idx] } else { BITRATES_V2[br_idx] };
    let pad = ((h[2] >> 1) & 1) as u32;
    let samples = if v1 { 1152 } else { 576 };
    let len = (samples / 8 * kbps * 1000 / rate + pad) as usize;
    Some(Frame { len, rate, channels: if (h[3] >> 6) & 3 == 3 { 1 } else { 2 }, samples })
}

/// Skip a leading ID3v2 tag.
fn skip_id3(d: &[u8]) -> usize {
    if d.len() >= 10 && &d[..3] == b"ID3" {
        let size = d[6..10].iter().fold(0usize, |a, &b| (a << 7) | (b & 0x7F) as usize);
        let footer = if d[5] & 0x10 != 0 { 10 } else { 0 };
        return (10 + size + footer).min(d.len());
    }
    0
}

/// Walk the frames of an MP3. Fails when `d` is not MP3 (needs two frames in a
/// row, or one frame that ends the stream, so random bytes do not pass).
pub fn mp3_info(d: &[u8]) -> Result<Mp3Info, VoiceError> {
    let not = || VoiceError("not an MP3 stream".into());
    let mut pos = skip_id3(d);
    // find the first real frame
    let first = loop {
        let Some(off) = d.get(pos..).and_then(|s| s.iter().position(|&b| b == 0xFF)) else { return Err(not()) };
        pos += off;
        if let Some(f) = frame_at(&d[pos..]) {
            let next = pos + f.len;
            if f.len > 4 && (frame_at(d.get(next..).unwrap_or(&[])).is_some() || next >= d.len().saturating_sub(128)) {
                break f;
            }
        }
        pos += 1;
    };
    let start = pos;
    let (mut samples, mut end) = (0u64, pos);
    while let Some(f) = d.get(end..).and_then(frame_at) {
        if f.len == 0 || end + f.len > d.len() {
            break;
        }
        samples += f.samples as u64;
        end += f.len;
    }
    if samples == 0 {
        return Err(not());
    }
    let samples = u32::try_from(samples).unwrap_or(u32::MAX);
    Ok(Mp3Info { rate: first.rate, channels: first.channels, samples, duration: samples as f64 / first.rate as f64, start, end })
}

/// The user's file as clean MP3 bytes. An MP3 is used as is (tags trimmed);
/// anything else (WAV, OGG, FLAC, M4A, ...) goes through `ffmpeg`, which must be on PATH.
pub fn load_as_mp3(path: &Path) -> Result<Vec<u8>, VoiceError> {
    let bytes = std::fs::read(path).map_err(|e| VoiceError(format!("{}: {e}", path.display())))?;
    if let Ok(i) = mp3_info(&bytes) {
        return Ok(bytes[i.start..i.end].to_vec());
    }
    let tmp = std::env::temp_dir().join(format!("dl-voice-{}-{}.mp3", std::process::id(), nanos()));
    let out = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-vn", "-map_metadata", "-1", "-codec:a", "libmp3lame", "-q:a", "2", "-ar", "44100"])
        .arg(&tmp)
        .output()
        .map_err(|_| VoiceError("this is not an MP3 and ffmpeg was not found on PATH. Use an MP3, or install ffmpeg.".into()))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(VoiceError(format!("ffmpeg could not read the file: {}", String::from_utf8_lossy(&out.stderr).trim())));
    }
    let converted = std::fs::read(&tmp).map_err(|e| VoiceError(e.to_string()));
    let _ = std::fs::remove_file(&tmp);
    let converted = converted?;
    let i = mp3_info(&converted)?;
    Ok(converted[i.start..i.end].to_vec())
}

fn nanos() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos())
}

/// Mint a new `.vsnd_c` for the clip `donor` from `mp3`. The donor keeps its
/// dependency info and loop flag; rate, channels, length and size are rewritten.
pub fn mint_clip(donor: &[u8], mp3: &[u8]) -> Result<(Vec<u8>, Mp3Info), VoiceError> {
    let info = mp3_info(mp3)?;
    let looped = morphic::sound::vsnd_looped(donor).unwrap_or(false);
    let params = morphic::VsndParams { rate: info.rate, channels: info.channels, sample_count: info.samples, duration: info.duration, looped };
    let out = morphic::encode_vsnd_c(donor, mp3, &params).map_err(|e| VoiceError(format!("the clip being replaced cannot be used as a template: {e}")))?;
    Ok((out, info))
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
    mint_clip(donor, &silent_mp3(0.5)).map(|(b, _)| b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MPEG1 Layer III, 128 kbps, 44100 Hz, stereo: 417-byte frames.
    fn frame() -> Vec<u8> {
        let mut f = vec![0xFF, 0xFB, 0x90, 0x00];
        f.resize(417, 0);
        f
    }

    #[test]
    fn counts_frames_and_trims_tags() {
        let mut d = b"ID3\x03\x00\x00\x00\x00\x00\x05hello".to_vec(); // 10-byte header + 5 bytes
        let start = d.len();
        for _ in 0..10 {
            d.extend(frame());
        }
        let end = d.len();
        d.extend_from_slice(&[b'T', b'A', b'G']);
        d.resize(d.len() + 125, 0);
        let i = mp3_info(&d).unwrap();
        assert_eq!((i.rate, i.channels, i.samples), (44100, 2, 11520));
        assert_eq!((i.start, i.end), (start, end));
        assert!((i.duration - 11520.0 / 44100.0).abs() < 1e-9);
    }

    #[test]
    fn silence_is_a_valid_mp3() {
        let m = silent_mp3(0.5);
        let i = mp3_info(&m).unwrap();
        assert_eq!((i.rate, i.channels, i.start, i.end), (44100, 1, 0, m.len()));
        assert!(i.duration >= 0.5 && i.duration < 0.55, "{}", i.duration);
        assert_eq!(mp3_info(&silent_mp3(0.0)).unwrap().samples, 1152);
    }

    #[test]
    fn rejects_non_mp3() {
        assert!(mp3_info(&[0u8; 4000]).is_err());
        assert!(mp3_info(&[0xFF, 0xFF, 0x00, 0x00, 1, 2, 3]).is_err());
        assert!(mp3_info(b"RIFF....WAVEfmt ").is_err());
        assert!(mp3_info(&[]).is_err());
    }

    #[test]
    fn mpeg2_and_mono() {
        // MPEG2 L3, 64 kbps (idx 8), 22050 Hz, mono: 72*64000/22050 = 208 bytes, 576 samples
        let mut f = vec![0xFF, 0xF3, 0x80, 0xC0];
        f.resize(208, 0);
        let d = [f.clone(), f.clone(), f].concat();
        let i = mp3_info(&d).unwrap();
        assert_eq!((i.rate, i.channels, i.samples), (22050, 1, 1728));
    }

    #[test]
    fn ffmpeg_converts_a_wav() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            return; // optional tool
        }
        let dir = std::env::temp_dir().join(format!("dl-voice-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("tone.wav");
        // 0.5 s of 8 kHz mono silence as PCM16 WAV
        let pcm = vec![0u8; 8000];
        let mut w = b"RIFF".to_vec();
        w.extend((36 + pcm.len() as u32).to_le_bytes());
        w.extend(b"WAVEfmt ");
        w.extend(16u32.to_le_bytes());
        w.extend(1u16.to_le_bytes());
        w.extend(1u16.to_le_bytes());
        w.extend(8000u32.to_le_bytes());
        w.extend(16000u32.to_le_bytes());
        w.extend(2u16.to_le_bytes());
        w.extend(16u16.to_le_bytes());
        w.extend(b"data");
        w.extend((pcm.len() as u32).to_le_bytes());
        w.extend(pcm);
        std::fs::write(&wav, w).unwrap();
        let mp3 = load_as_mp3(&wav).unwrap();
        let i = mp3_info(&mp3).unwrap();
        assert_eq!(i.rate, 44100);
        assert!((i.duration - 0.5).abs() < 0.1, "{}", i.duration);
        assert!(load_as_mp3(&dir.join("missing.wav")).is_err());
        std::fs::remove_dir_all(dir).ok();
    }
}
