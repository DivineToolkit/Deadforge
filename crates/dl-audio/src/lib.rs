//! Audio editing for voicelines.
//!
//! Everything works on [`Pcm`] (f32, one `Vec` per channel). Edits are [`Op`]s applied in
//! order, so the UI can keep an edit list, show it, undo the last step, and replay it from
//! the original clip. Times are seconds on the clip as it stands when the op runs.

use serde::{Deserialize, Serialize};
use std::fmt;

mod codec;
pub mod library;
pub use codec::{decode, encode_mp3, is_mp3, Encoded, GAME_RATE};

/// Sample rates read or resampled: the lowest MP3 rate to the highest common studio rate.
pub const MIN_RATE: u32 = 8_000;
pub const MAX_RATE: u32 = 384_000;
/// Longest audio decoded or encoded; the game's longest sound is under five minutes.
pub const MAX_SECONDS: u32 = 600;

/// A sample that is not a number (NaN, infinity) as silence: the encoder cannot take one.
pub(crate) fn finite(s: f32) -> f32 {
    if s.is_finite() {
        s
    } else {
        0.0
    }
}

pub(crate) fn check_rate(rate: u32) -> Result<(), AudioError> {
    if !(MIN_RATE..=MAX_RATE).contains(&rate) {
        return bad(format!("sample rate {rate} Hz: audio files are {MIN_RATE} to {MAX_RATE} Hz"));
    }
    Ok(())
}

pub(crate) fn check_length(frames: usize, rate: u32) -> Result<(), AudioError> {
    if frames as u64 > u64::from(rate) * u64::from(MAX_SECONDS) {
        return bad(format!("the audio is longer than {} minutes, the longest allowed", MAX_SECONDS / 60));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pcm {
    pub rate: u32,
    /// One vector per channel, all the same length.
    pub data: Vec<Vec<f32>>,
}

impl Pcm {
    pub fn channels(&self) -> usize {
        self.data.len()
    }
    pub fn len(&self) -> usize {
        self.data.first().map_or(0, |c| c.len())
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn duration(&self) -> f64 {
        if self.rate == 0 {
            0.0
        } else {
            self.len() as f64 / self.rate as f64
        }
    }
    fn idx(&self, secs: f64) -> usize {
        ((secs.max(0.0) * self.rate as f64).round() as usize).min(self.len())
    }
    fn peak(&self) -> f32 {
        self.data.iter().flatten().fold(0.0f32, |m, s| m.max(s.abs()))
    }
}

#[derive(Debug)]
pub enum AudioError {
    Decode(String),
    Encode(String),
    Invalid(String),
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AudioError::Decode(m) => write!(f, "could not read audio: {m}"),
            AudioError::Encode(m) => write!(f, "could not write mp3: {m}"),
            AudioError::Invalid(m) => write!(f, "{m}"),
        }
    }
}
impl std::error::Error for AudioError {}

fn bad<T>(m: impl Into<String>) -> Result<T, AudioError> {
    Err(AudioError::Invalid(m.into()))
}

/// One edit step. The JSON form (`{"op":"trim","start":0.2,"end":1.5}`) is what the UI sends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    /// Keep only `start..end`.
    Trim {
        start: f64,
        end: f64,
    },
    /// Remove `start..end` and join what is left.
    Cut {
        start: f64,
        end: f64,
    },
    Gain {
        db: f64,
    },
    /// Scale so the loudest sample sits at `peak_db` (for example -1).
    Normalize {
        peak_db: f64,
    },
    FadeIn {
        secs: f64,
    },
    FadeOut {
        secs: f64,
    },
    Reverse,
    /// Tape-style: 2.0 is twice as fast and an octave up. Pitch moves with speed.
    Speed {
        factor: f64,
    },
    Echo {
        delay_ms: f64,
        feedback: f64,
        mix: f64,
    },
    /// Walkie-talkie: band-limit to roughly 400 Hz to 3.4 kHz and add light distortion.
    Radio,
    /// Drop quiet audio at the start and end.
    TrimSilence {
        threshold_db: f64,
    },
    /// Mix all channels down to one.
    Mono,
}

pub fn apply_all(pcm: &mut Pcm, ops: &[Op]) -> Result<(), AudioError> {
    for op in ops {
        apply(pcm, op)?;
    }
    Ok(())
}

fn db_to_lin(db: f64) -> f32 {
    10f64.powf(db / 20.0) as f32
}

fn span(pcm: &Pcm, start: f64, end: f64) -> Result<(usize, usize), AudioError> {
    if !start.is_finite() || !end.is_finite() {
        return bad("times must be numbers");
    }
    if end <= start {
        return bad("the end must be after the start");
    }
    let (a, b) = (pcm.idx(start), pcm.idx(end));
    if b <= a {
        return bad("that range is empty");
    }
    Ok((a, b))
}

pub fn apply(pcm: &mut Pcm, op: &Op) -> Result<(), AudioError> {
    if pcm.channels() == 0 || pcm.is_empty() {
        return bad("the clip is empty");
    }
    match *op {
        Op::Trim { start, end } => {
            let (a, b) = span(pcm, start, end)?;
            for c in &mut pcm.data {
                *c = c[a..b].to_vec();
            }
        }
        Op::Cut { start, end } => {
            let (a, b) = span(pcm, start, end)?;
            if a == 0 && b >= pcm.len() {
                return bad("cutting that would leave nothing");
            }
            for c in &mut pcm.data {
                c.drain(a..b);
            }
        }
        Op::Gain { db } => {
            if !(-60.0..=40.0).contains(&db) {
                return bad("volume change must be between -60 and +40 dB");
            }
            let g = db_to_lin(db);
            for s in pcm.data.iter_mut().flatten() {
                *s *= g;
            }
        }
        Op::Normalize { peak_db } => {
            if !(-60.0..=0.0).contains(&peak_db) {
                return bad("normalize target must be between -60 and 0 dB");
            }
            let peak = pcm.peak();
            if peak > 1e-9 {
                let g = db_to_lin(peak_db) / peak;
                for s in pcm.data.iter_mut().flatten() {
                    *s *= g;
                }
            }
        }
        Op::FadeIn { secs } | Op::FadeOut { secs } => {
            if !secs.is_finite() || secs <= 0.0 {
                return bad("fade length must be above 0");
            }
            let n = pcm.idx(secs);
            if n == 0 {
                return Ok(());
            }
            let fade_in = matches!(op, Op::FadeIn { .. });
            for c in &mut pcm.data {
                let len = c.len();
                for i in 0..n {
                    let g = i as f32 / n as f32;
                    let at = if fade_in { i } else { len - 1 - i };
                    c[at] *= g;
                }
            }
        }
        Op::Reverse => {
            for c in &mut pcm.data {
                c.reverse();
            }
        }
        Op::Speed { factor } => {
            if !(0.25..=4.0).contains(&factor) {
                return bad("speed must be between 0.25x and 4x");
            }
            for c in &mut pcm.data {
                *c = change_speed(c, factor);
            }
        }
        Op::Echo { delay_ms, feedback, mix } => {
            if !(20.0..=2000.0).contains(&delay_ms) {
                return bad("echo delay must be 20 to 2000 ms");
            }
            if !(0.0..=0.95).contains(&feedback) || !(0.0..=1.0).contains(&mix) {
                return bad("echo feedback must be 0 to 0.95 and mix 0 to 1");
            }
            let d = ((delay_ms / 1000.0) * pcm.rate as f64).round().max(1.0) as usize;
            let reps = if feedback <= 0.0 { 1 } else { (0.001f64.ln() / feedback.ln()).ceil().clamp(1.0, 8.0) as usize };
            let (fb, mx) = (feedback as f32, mix as f32);
            for c in &mut pcm.data {
                let n = c.len() + d * reps;
                let mut x = std::mem::take(c);
                x.resize(n, 0.0);
                let mut wet = vec![0.0f32; n];
                for i in d..n {
                    wet[i] = x[i - d] + fb * wet[i - d];
                }
                for i in 0..n {
                    x[i] += mx * wet[i];
                }
                *c = x;
            }
        }
        Op::Radio => {
            let before = pcm.peak();
            let hi = (pcm.rate as f64 * 0.45).min(3400.0);
            for c in &mut pcm.data {
                let mut stages =
                    [Biquad::highpass(pcm.rate, 400.0), Biquad::highpass(pcm.rate, 400.0), Biquad::lowpass(pcm.rate, hi), Biquad::lowpass(pcm.rate, hi)];
                for s in c.iter_mut() {
                    let mut v = *s as f64;
                    for st in &mut stages {
                        v = st.run(v);
                    }
                    // Light squash for the "cheap speaker" edge.
                    *s = ((v * 2.5).tanh() / 2.5f64.tanh()) as f32;
                }
            }
            let after = pcm.peak();
            if after > 1e-9 && before > 1e-9 {
                // Restore the level, but never boost more than 12 dB (a clip with nothing in
                // the voice band would otherwise come back as amplified filter ringing).
                let g = (before / after).min(4.0);
                for s in pcm.data.iter_mut().flatten() {
                    *s *= g;
                }
            }
        }
        Op::TrimSilence { threshold_db } => {
            if !(-90.0..=-10.0).contains(&threshold_db) {
                return bad("silence threshold must be between -90 and -10 dB");
            }
            let thr = db_to_lin(threshold_db);
            let len = pcm.len();
            let loud = |i: usize| pcm.data.iter().any(|c| c[i].abs() > thr);
            let first = (0..len).find(|&i| loud(i));
            let last = (0..len).rev().find(|&i| loud(i));
            let (Some(first), Some(last)) = (first, last) else {
                return bad("the clip is silent at that threshold");
            };
            let pad = (pcm.rate as usize) / 100; // keep 10 ms either side
            let a = first.saturating_sub(pad);
            let b = (last + 1 + pad).min(len);
            for c in &mut pcm.data {
                *c = c[a..b].to_vec();
            }
        }
        Op::Mono => {
            let n = pcm.channels();
            if n > 1 {
                let len = pcm.len();
                let mixed: Vec<f32> = (0..len).map(|i| pcm.data.iter().map(|c| c[i]).sum::<f32>() / n as f32).collect();
                pcm.data = vec![mixed];
            }
        }
    }
    Ok(())
}

/// Cut one clip into two at `at` seconds. The editor saves both as separate takes.
pub fn split(pcm: &Pcm, at: f64) -> Result<(Pcm, Pcm), AudioError> {
    if !at.is_finite() {
        return bad("split point must be a number");
    }
    let i = pcm.idx(at);
    if i == 0 || i >= pcm.len() {
        return bad("the split point must be inside the clip");
    }
    let part = |a: usize, b: usize| Pcm { rate: pcm.rate, data: pcm.data.iter().map(|c| c[a..b].to_vec()).collect() };
    Ok((part(0, i), part(i, pcm.len())))
}

/// `n` waveform buckets for drawing: the loudest absolute sample in each, 0..=1 and up.
pub fn peaks(pcm: &Pcm, n: usize) -> Vec<f32> {
    let n = n.max(1);
    let len = pcm.len();
    if len == 0 {
        return vec![0.0; n];
    }
    (0..n)
        .map(|k| {
            let a = (k * len / n).min(len - 1);
            let b = ((k + 1) * len / n).max(a + 1).min(len);
            pcm.data.iter().flat_map(|c| c[a..b].iter()).fold(0.0f32, |m, s| m.max(s.abs()))
        })
        .collect()
}

/// Linear-interpolation resample to a new rate (keeps duration and pitch).
pub fn resample(pcm: &Pcm, to: u32) -> Result<Pcm, AudioError> {
    check_rate(pcm.rate)?;
    check_rate(to)?;
    check_length(pcm.len(), pcm.rate)?;
    if to == pcm.rate || pcm.is_empty() {
        return Ok(pcm.clone());
    }
    let factor = pcm.rate as f64 / to as f64; // source samples per output sample
    Ok(Pcm { rate: to, data: pcm.data.iter().map(|c| change_speed(c, factor)).collect() })
}

/// Read samples `factor` times faster (output is `len / factor` long).
fn change_speed(c: &[f32], factor: f64) -> Vec<f32> {
    let n = ((c.len() as f64 / factor).round() as usize).max(1);
    let last = c.len() - 1;
    (0..n)
        .map(|i| {
            let pos = i as f64 * factor;
            let j = (pos.floor() as usize).min(last);
            let t = (pos - j as f64) as f32;
            let (a, b) = (finite(c[j]), finite(c[(j + 1).min(last)]));
            a + (b - a) * t
        })
        .collect()
}

/// RBJ cookbook biquad, direct form II transposed.
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn new(rate: u32, f: f64, high: bool) -> Self {
        let w0 = 2.0 * std::f64::consts::PI * f / rate as f64;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let (b0, b1) = if high { ((1.0 + cos) / 2.0, -(1.0 + cos)) } else { ((1.0 - cos) / 2.0, 1.0 - cos) };
        Biquad { b0: b0 / a0, b1: b1 / a0, b2: b0 / a0, a1: -2.0 * cos / a0, a2: (1.0 - alpha) / a0, z1: 0.0, z2: 0.0 }
    }
    fn highpass(rate: u32, f: f64) -> Self {
        Self::new(rate, f, true)
    }
    fn lowpass(rate: u32, f: f64) -> Self {
        Self::new(rate, f, false)
    }
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, secs: f64, hz: f32, amp: f32) -> Pcm {
        let n = (rate as f64 * secs) as usize;
        let d = (0..n).map(|i| amp * (2.0 * std::f32::consts::PI * hz * i as f32 / rate as f32).sin()).collect();
        Pcm { rate, data: vec![d] }
    }

    fn rms(c: &[f32]) -> f32 {
        (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32).sqrt()
    }

    #[test]
    fn trim_and_cut_lengths() {
        let mut p = tone(1000, 2.0, 5.0, 0.5);
        apply(&mut p, &Op::Trim { start: 0.5, end: 1.5 }).unwrap();
        assert_eq!(p.len(), 1000);
        apply(&mut p, &Op::Cut { start: 0.25, end: 0.75 }).unwrap();
        assert_eq!(p.len(), 500);
        assert!(apply(&mut p, &Op::Cut { start: 0.0, end: 99.0 }).is_err());
        assert!(apply(&mut p, &Op::Trim { start: 1.0, end: 0.5 }).is_err());
    }

    #[test]
    fn split_covers_the_whole_clip() {
        let p = tone(1000, 1.0, 5.0, 0.5);
        let (a, b) = split(&p, 0.3).unwrap();
        assert_eq!((a.len(), b.len()), (300, 700));
        assert!(split(&p, 0.0).is_err() && split(&p, 5.0).is_err());
    }

    #[test]
    fn gain_and_normalize() {
        let mut p = tone(8000, 0.2, 440.0, 0.25);
        apply(&mut p, &Op::Gain { db: 6.0206 }).unwrap();
        assert!((p.peak() - 0.5).abs() < 0.01);
        apply(&mut p, &Op::Normalize { peak_db: -6.0206 }).unwrap();
        assert!((p.peak() - 0.5).abs() < 0.001);
    }

    #[test]
    fn fades_reach_silence_at_the_edges() {
        let mut p = Pcm { rate: 1000, data: vec![vec![1.0; 1000]] };
        apply(&mut p, &Op::FadeIn { secs: 0.1 }).unwrap();
        apply(&mut p, &Op::FadeOut { secs: 0.1 }).unwrap();
        let c = &p.data[0];
        assert_eq!(c[0], 0.0);
        assert_eq!(c[999], 0.0);
        assert!((c[500] - 1.0).abs() < 1e-6);
        assert!(c[50] > 0.4 && c[50] < 0.6);
    }

    #[test]
    fn reverse_twice_is_identity() {
        let orig = tone(1000, 0.3, 7.0, 0.5);
        let mut p = orig.clone();
        apply(&mut p, &Op::Reverse).unwrap();
        assert_ne!(p, orig);
        apply(&mut p, &Op::Reverse).unwrap();
        assert_eq!(p, orig);
    }

    #[test]
    fn speed_changes_length() {
        let mut p = tone(8000, 1.0, 100.0, 0.5);
        apply(&mut p, &Op::Speed { factor: 2.0 }).unwrap();
        assert_eq!(p.len(), 4000);
        apply(&mut p, &Op::Speed { factor: 0.5 }).unwrap();
        assert_eq!(p.len(), 8000);
        assert!(apply(&mut p, &Op::Speed { factor: 9.0 }).is_err());
    }

    #[test]
    fn echo_adds_a_tail_and_a_repeat() {
        let mut d = vec![0.0f32; 1000];
        d[0] = 1.0;
        let mut p = Pcm { rate: 1000, data: vec![d] };
        apply(&mut p, &Op::Echo { delay_ms: 100.0, feedback: 0.5, mix: 1.0 }).unwrap();
        assert!(p.len() > 1000);
        assert!((p.data[0][0] - 1.0).abs() < 1e-6);
        assert!((p.data[0][100] - 1.0).abs() < 1e-6, "first repeat");
        assert!((p.data[0][200] - 0.5).abs() < 1e-6, "second repeat is quieter");
    }

    #[test]
    fn radio_cuts_lows_and_highs_but_keeps_the_voice_band() {
        let rate = 16000;
        let (mut low, mut mid, mut high) = (tone(rate, 0.5, 60.0, 0.4), tone(rate, 0.5, 1000.0, 0.4), tone(rate, 0.5, 7000.0, 0.4));
        for p in [&mut low, &mut mid, &mut high] {
            apply(p, &Op::Radio).unwrap();
        }
        // Skip the filter warm-up at the start.
        let r = |p: &Pcm| rms(&p.data[0][2000..]);
        assert!(r(&mid) > 3.0 * r(&low), "{} vs {}", r(&mid), r(&low));
        assert!(r(&mid) > 3.0 * r(&high), "{} vs {}", r(&mid), r(&high));
    }

    #[test]
    fn trim_silence_keeps_a_little_padding() {
        let mut d = vec![0.0f32; 1000];
        for s in &mut d[400..600] {
            *s = 0.5;
        }
        let mut p = Pcm { rate: 1000, data: vec![d] };
        apply(&mut p, &Op::TrimSilence { threshold_db: -40.0 }).unwrap();
        assert_eq!(p.len(), 200 + 2 * 10);
        let mut quiet = Pcm { rate: 1000, data: vec![vec![0.0; 100]] };
        assert!(apply(&mut quiet, &Op::TrimSilence { threshold_db: -40.0 }).is_err());
    }

    #[test]
    fn mono_mixes_channels() {
        let mut p = Pcm { rate: 1000, data: vec![vec![1.0; 10], vec![0.0; 10]] };
        apply(&mut p, &Op::Mono).unwrap();
        assert_eq!(p.channels(), 1);
        assert!((p.data[0][3] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn peaks_has_n_buckets() {
        let p = tone(1000, 1.0, 5.0, 0.5);
        let pk = peaks(&p, 100);
        assert_eq!(pk.len(), 100);
        assert!(pk.iter().all(|v| *v <= 0.5 + 1e-6));
        assert_eq!(peaks(&Pcm { rate: 1000, data: vec![vec![]] }, 8).len(), 8);
    }

    #[test]
    fn ops_round_trip_as_json() {
        let ops = vec![Op::Trim { start: 0.2, end: 1.5 }, Op::Reverse, Op::Echo { delay_ms: 200.0, feedback: 0.4, mix: 0.5 }];
        let s = serde_json::to_string(&ops).unwrap();
        assert!(s.contains(r#""op":"trim""#) && s.contains(r#""op":"reverse""#));
        assert_eq!(serde_json::from_str::<Vec<Op>>(&s).unwrap(), ops);
    }
}
