//! New files for many clips at once: the user's sounds, each clip with its own, or silence.

use std::fmt::Display;

use s2_sound::SoundInfo;

use crate::{mint_clip, mint_silent, Prepared, VoiceError};

/// The clips by path, each with its new `.vsnd_c`.
pub type NewClips = Vec<(String, Vec<u8>)>;

pub struct Minted {
    pub clips: NewClips,
    /// What the last one holds.
    pub last: Option<SoundInfo>,
    /// Most times one sound was used.
    pub max_uses: usize,
}

/// One new file for each of `work`, from the clip `read` gives. `step` hears of each before it is made and once
/// after the last; its error stops the work.
fn mint<W, D: AsRef<[u8]>, R: Display, E: From<VoiceError>>(
    work: Vec<(String, W)>,
    read: impl Fn(&str) -> Result<D, R>,
    step: impl Fn(usize, usize, &str) -> Result<(), E>,
    mut make: impl FnMut(W, &[u8]) -> Result<Vec<u8>, VoiceError>,
) -> Result<NewClips, E> {
    let total = work.len();
    let mut out = Vec::with_capacity(total);
    for (i, (clip, w)) in work.into_iter().enumerate() {
        step(i, total, &clip)?;
        let donor = read(&clip).map_err(|e| VoiceError(format!("{clip}: {e}")))?;
        let made = make(w, donor.as_ref()).map_err(|e| VoiceError(format!("{clip}: {e}")))?;
        out.push((clip, made));
    }
    step(total, total, "")?;
    Ok(out)
}

/// The clips of `plan` playing the sound of `audio` each is given (see [`crate::spread_files`]).
pub fn mint_plan<D: AsRef<[u8]>, R: Display, E: From<VoiceError>>(
    plan: Vec<(String, usize)>,
    audio: &[Prepared],
    read: impl Fn(&str) -> Result<D, R>,
    step: impl Fn(usize, usize, &str) -> Result<(), E>,
) -> Result<Minted, E> {
    let mut uses = vec![0usize; audio.len()];
    let mut last = None;
    let clips = mint(plan, read, step, |sound, donor| {
        let (bytes, info) = mint_clip(donor, &audio[sound])?;
        uses[sound] += 1;
        last = Some(info);
        Ok(bytes)
    })?;
    Ok(Minted { clips, last, max_uses: uses.into_iter().max().unwrap_or(0) })
}

/// The clips, silent.
pub fn mint_silence<D: AsRef<[u8]>, R: Display, E: From<VoiceError>>(
    clips: Vec<String>,
    read: impl Fn(&str) -> Result<D, R>,
    step: impl Fn(usize, usize, &str) -> Result<(), E>,
) -> Result<NewClips, E> {
    mint(clips.into_iter().map(|c| (c, ())).collect(), read, step, |(), donor| mint_silent(donor))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prepare;
    use crate::testdata::{clip, wav};
    use std::cell::RefCell;

    fn read(path: &str) -> Result<Vec<u8>, String> {
        if path.starts_with("gone") {
            return Err("not found".into());
        }
        Ok(clip(1, 1000, -1))
    }

    fn go_on(_: usize, _: usize, _: &str) -> Result<(), VoiceError> {
        Ok(())
    }

    fn names(all: &[&str]) -> Vec<String> {
        all.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn each_clip_gets_the_sound_of_the_plan() {
        let audio = [prepare(&wav(44100, 1, 4410)).unwrap(), prepare(&wav(44100, 1, 8820)).unwrap()];
        let plan = vec![("a".to_string(), 1), ("b".into(), 0), ("c".into(), 1)];
        let made = mint_plan(plan, &audio, read, go_on).unwrap();
        let want = |s: usize| mint_clip(&clip(1, 1000, -1), &audio[s]).unwrap().0;
        assert_eq!(made.clips, [("a".to_string(), want(1)), ("b".into(), want(0)), ("c".into(), want(1))]);
        assert_eq!((made.last.unwrap().sample_count, made.max_uses), (8820, 2));
    }

    #[test]
    fn silence_is_made_from_each_clip_and_a_missing_one_is_named() {
        let made = mint_silence(names(&["a"]), read, go_on).unwrap();
        assert_eq!(made, [("a".to_string(), mint_silent(&clip(1, 1000, -1)).unwrap())]);
        assert_eq!(mint_silence(names(&["a", "gone_1"]), read, go_on).unwrap_err().0, "gone_1: not found");
        let bad = |_: &str| Ok::<_, String>(vec![1u8, 2, 3]);
        assert!(mint_silence(names(&["a"]), bad, go_on).unwrap_err().0.starts_with("a: the clip being replaced cannot be used"));
    }

    #[test]
    fn it_tells_of_every_clip_and_stops_when_told() {
        let told = RefCell::new(Vec::new());
        let until = |stop: usize| {
            told.borrow_mut().clear();
            mint_silence(names(&["a", "b"]), read, |done, total, item| {
                told.borrow_mut().push((done, total, item.to_string()));
                if done == stop {
                    return Err(VoiceError("stopped".into()));
                }
                Ok(())
            })
        };
        assert!(until(9).is_ok());
        assert_eq!(*told.borrow(), [(0, 2, "a".to_string()), (1, 2, "b".into()), (2, 2, String::new())]);
        for stop in 0..=2 {
            assert_eq!(until(stop).unwrap_err().0, "stopped");
            assert_eq!(told.borrow().len(), stop + 1);
        }
    }
}
