//! `vsnd_duration` of the events that play edited clips, set as the sound compiler sets it.

use std::collections::BTreeMap;

use s2_sound::{Sound, SoundEvents};

use crate::{compiled_clip, VoiceError};

/// `events` (a `.vsndevts_c`) with `vsnd_duration` of every event that names a clip in `edited` set to the
/// length of its longest clip; `None` when no byte changes. `read` gives the clips that are not edited.
pub fn update_durations<B: AsRef<[u8]>>(
    events: &[u8],
    edited: &BTreeMap<String, B>,
    read: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<Option<Vec<u8>>, VoiceError> {
    let err = |e: s2_sound::Error| VoiceError(format!("cannot update its durations: {e}"));
    let mut file = SoundEvents::parse(events).map_err(err)?;
    let touched: Vec<(String, Vec<String>)> = file
        .events()
        .map(|e| (e.name.to_owned(), e.vsnd_files().into_iter().map(compiled_clip).collect::<Vec<_>>()))
        .filter(|(_, clips)| clips.iter().any(|c| edited.contains_key(c)))
        .collect();
    for (name, clips) in touched {
        let mut sounds = Vec::new();
        for c in &clips {
            let parsed = match edited.get(c) {
                Some(b) => Sound::parse(b.as_ref()),
                None => match read(c) {
                    Some(b) => Sound::parse(&b),
                    // A clip the game does not have counts as no length.
                    None => continue,
                },
            };
            sounds.push(parsed.map_err(|e| VoiceError(format!("{c}: {e}")))?);
        }
        file.update_duration(&name, &sounds.iter().collect::<Vec<_>>()).map_err(err)?;
    }
    let out = file.to_bytes().map_err(err)?;
    Ok((out != events).then_some(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdata::{clip, events};
    use s2_kv3::Value;

    fn event(files: Value, duration: f64) -> Value {
        Value::Object(vec![("vsnd_files".into(), files), ("vsnd_duration".into(), Value::Double(duration))])
    }

    fn one(path: &str) -> Value {
        Value::String(path.into())
    }

    fn pool(paths: &[&str]) -> Value {
        Value::Array(paths.iter().map(|p| one(p)).collect())
    }

    fn duration(file: &[u8], name: &str) -> Option<f64> {
        SoundEvents::parse(file).unwrap().get(name).unwrap().vsnd_duration()
    }

    #[test]
    fn an_event_that_plays_an_edited_clip_takes_the_length_of_its_longest_clip() {
        let file = events(vec![
            ("a_line", event(one("sounds/vo/a.vsnd"), 1.5)),
            ("b_line", event(one("sounds/vo/b.vsnd"), 2.0)),
            ("pool", event(pool(&["sounds/vo/a.vsnd", "sounds/vo/c.vsnd"]), 1.5)),
            ("missing", event(pool(&["sounds/vo/a.vsnd", "sounds/vo/gone.vsnd"]), 1.5)),
        ]);
        let edited = BTreeMap::from([("sounds/vo/a.vsnd_c".to_string(), clip(1, 22050, -1))]);
        let read = |p: &str| (p == "sounds/vo/c.vsnd_c").then(|| clip(1, 44100, -1));
        let out = update_durations(&file, &edited, &read).unwrap().unwrap();
        let got: Vec<Option<f64>> = ["a_line", "b_line", "pool", "missing"].iter().map(|n| duration(&out, n)).collect();
        assert_eq!(got, [Some(0.5), Some(2.0), Some(1.0), Some(0.5)]);
    }

    #[test]
    fn nothing_changes_when_no_event_plays_an_edited_clip_or_its_length_is_the_same() {
        let file = events(vec![("a_line", event(one("sounds/vo/a.vsnd"), 0.5))]);
        let none = |_: &str| None;
        let other = BTreeMap::from([("sounds/vo/z.vsnd_c".to_string(), clip(1, 22050, -1))]);
        assert_eq!(update_durations(&file, &other, &none).unwrap(), None);
        let same = BTreeMap::from([("sounds/vo/a.vsnd_c".to_string(), clip(1, 22050, -1))]);
        assert_eq!(update_durations(&file, &same, &none).unwrap(), None);
    }

    #[test]
    fn a_file_or_clip_that_cannot_be_read_is_an_error() {
        let file = events(vec![("a_line", event(one("sounds/vo/a.vsnd"), 1.5))]);
        let edited = BTreeMap::from([("sounds/vo/a.vsnd_c".to_string(), vec![1u8, 2, 3])]);
        assert!(update_durations(&file, &edited, &|_| None).unwrap_err().0.starts_with("sounds/vo/a.vsnd_c: "));
        assert!(update_durations(&[0u8; 40], &edited, &|_| None).unwrap_err().0.starts_with("cannot update its durations: "));
    }
}
