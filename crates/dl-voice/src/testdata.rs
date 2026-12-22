//! Game files made by hand, laid out as the game's.

use s2_kv3::{Compression, Document, Guid, Header, Node, Value, Version};
use s2_resource::{FourCC, ResourceBuf};

fn kv3(v: &Value) -> Vec<u8> {
    let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
    Document::new(header, Node::from_value(v, Version::V5).unwrap()).encode().unwrap()
}

fn obj(members: Vec<(&str, Value)>) -> Value {
    Value::Object(members.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

fn text(s: &str) -> Value {
    Value::String(s.to_owned())
}

/// A clip of `count` silent PCM16 samples at 44.1 kHz with a 50 ms RMS envelope; `loop_start` -1 plays once.
pub fn clip(channels: u64, count: u64, loop_start: i64) -> Vec<u8> {
    let stream = vec![0u8; (count * channels * 2) as usize];
    let duration = s2_sound::duration_of(count as u32, 44100);
    let point = |x: f64| {
        obj(vec![("x", Value::Double(x)), ("y", Value::Double(0.0)), ("m_flSlopeIncoming", Value::Double(0.0)), ("m_flSlopeOutgoing", Value::Double(0.0))])
    };
    let tangent = || obj(vec![("m_nIncomingTangent", text("CURVE_TANGENT_LINEAR")), ("m_nOutgoingTangent", text("CURVE_TANGENT_LINEAR"))]);
    let ctrl = obj(vec![
        ("_class", text("CVoiceContainerDefault")),
        (
            "m_vSound",
            obj(vec![
                ("m_nRate", Value::Int(44100)),
                ("m_nFormat", text("PCM16")),
                ("m_nChannels", if channels == 1 { Value::Int(1) } else { Value::UInt(channels) }),
                ("m_nLoopStart", Value::Int(loop_start)),
                ("m_nSampleCount", Value::UInt(count)),
                ("m_flDuration", Value::Double(duration)),
                ("m_Sentences", Value::Array(vec![])),
                ("m_nStreamingSize", Value::UInt(stream.len() as u64)),
                ("m_nSeekTable", Value::Array(vec![])),
                ("m_nLoopEnd", Value::Int(0)),
                ("m_encodedHeader", Value::Blob(vec![])),
            ]),
        ),
        (
            "m_pEnvelopeAnalyzer",
            obj(vec![
                ("_class", text("CVoiceContainerEnvelopeAnalyzer")),
                ("m_bRegenerateCurveOnCompile", Value::Bool(true)),
                (
                    "m_curve",
                    obj(vec![
                        ("m_spline", Value::Array(vec![point(0.0), point(0.05)])),
                        ("m_tangents", Value::Array(vec![tangent(), tangent()])),
                        ("m_vDomainMins", Value::Array(vec![Value::Double(0.0), Value::Double(0.0)])),
                        ("m_vDomainMaxs", Value::Array(vec![Value::Double(duration), Value::Double(1.0)])),
                    ]),
                ),
                ("m_mode", text("RMS")),
                ("m_fAnalysisWindowMs", Value::Double(50.0)),
                ("m_flThreshold", Value::Double(f64::from(0.01f32))),
            ]),
        ),
    ]);
    let mut buf = ResourceBuf::new(5);
    buf.push(FourCC::RED2, kv3(&obj(vec![("m_InputDependencies", Value::Array(vec![]))]))).unwrap();
    buf.push(FourCC::DATA, Vec::new()).unwrap();
    buf.push(FourCC(*b"CTRL"), kv3(&ctrl)).unwrap();
    buf.set_tail(stream);
    buf.encode()
}

/// A sound event file holding `events` (name, fields).
pub fn events(events: Vec<(&str, Value)>) -> Vec<u8> {
    let mut buf = ResourceBuf::new(1);
    buf.push(FourCC::RED2, kv3(&obj(vec![("m_InputDependencies", Value::Array(vec![]))]))).unwrap();
    buf.push(FourCC::DATA, kv3(&obj(events))).unwrap();
    buf.encode()
}

/// The same with a damaged `RED2` block: the events can be read, the file cannot be rebuilt.
pub fn torn_events(events: Vec<(&str, Value)>) -> Vec<u8> {
    let mut buf = ResourceBuf::new(1);
    buf.push(FourCC::RED2, b"torn".to_vec()).unwrap();
    buf.push(FourCC::DATA, kv3(&obj(events))).unwrap();
    buf.encode()
}

/// Half a second of a mono tone as MP3 at `rate`: VBR or constant bitrate, with or without the tag frame.
#[cfg(test)]
pub fn mp3(rate: u32, constant: bool, tag: bool) -> Vec<u8> {
    use mp3lame_encoder::{Bitrate, Builder, FlushGap, MonoPcm, VbrMode};
    let pcm: Vec<f32> = (0..rate / 2).map(|i| 0.3 * (i as f32 * 0.05).sin()).collect();
    let mut b = Builder::new().unwrap();
    b.set_num_channels(1).unwrap();
    b.set_sample_rate(rate).unwrap();
    if constant {
        b.set_vbr_mode(VbrMode::Off).unwrap();
        b.set_brate(Bitrate::Kbps128).unwrap();
    } else {
        b.set_vbr_mode(VbrMode::Mtrh).unwrap();
    }
    b.set_to_write_vbr_tag(tag).unwrap();
    let mut enc = b.build().unwrap();
    let mut out = Vec::with_capacity(mp3lame_encoder::max_required_buffer_size(pcm.len()) + 7200);
    enc.encode_to_vec(MonoPcm(&pcm), &mut out).unwrap();
    enc.flush_to_vec::<FlushGap>(&mut out).unwrap();
    if tag {
        let mut t = Vec::with_capacity(enc.lame_tag_size());
        let n = enc.lame_tag_encode_to_vec(&mut t).unwrap().get();
        out[..n].copy_from_slice(&t);
    }
    out
}

/// `frames` of a 16-bit tone as a WAV file.
pub fn wav(rate: u32, channels: u16, frames: u32) -> Vec<u8> {
    let samples: Vec<i16> = (0..frames * u32::from(channels)).map(|i| ((i as f32 * 0.05).sin() * 12000.0) as i16).collect();
    let bytes = (samples.len() * 2) as u32;
    let mut w = b"RIFF".to_vec();
    w.extend((36 + bytes).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend(1u16.to_le_bytes());
    w.extend(channels.to_le_bytes());
    w.extend(rate.to_le_bytes());
    w.extend((rate * u32::from(channels) * 2).to_le_bytes());
    w.extend((channels * 2).to_le_bytes());
    w.extend(16u16.to_le_bytes());
    w.extend(b"data");
    w.extend(bytes.to_le_bytes());
    for s in samples {
        w.extend(s.to_le_bytes());
    }
    w
}
