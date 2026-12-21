//! `vsnd_duration` of the events that play edited clips, set as the sound compiler sets it.

use std::collections::{BTreeMap, BTreeSet};

use s2_sound::{Sound, SoundEvents};
use s2_vpk::Layers;

use crate::{compiled_clip, VoiceError};

/// Which events files name each clip, over every `.vsndevts_c` of the merged view (mod over game).
#[derive(Debug, Default)]
pub struct EventsMap {
    files: Vec<String>,
    by_clip: BTreeMap<String, Vec<usize>>,
    /// Files that could not be read or parsed, with why.
    unreadable: Vec<(String, String)>,
}

impl EventsMap {
    pub fn build(layers: &Layers) -> Self {
        let mut paths: Vec<&str> = layers.entries().map(|(_, e)| e.path()).filter(|p| p.ends_with(".vsndevts_c")).collect();
        paths.sort_unstable();
        let mut map = Self::default();
        for p in paths {
            map.add(p, layers.read(p).map_err(|e| e.to_string()));
        }
        map
    }

    /// Adds one events file, or why it could not be read.
    pub fn add(&mut self, path: &str, bytes: Result<Vec<u8>, String>) {
        let file = match bytes.and_then(|b| SoundEvents::parse(&b).map_err(|e| format!("cannot update its durations: {e}"))) {
            Ok(f) => f,
            Err(e) => {
                self.unreadable.push((path.to_string(), e));
                return;
            }
        };
        let at = self.files.len();
        self.files.push(path.to_string());
        for c in file.events().flat_map(|e| e.vsnd_files()).map(compiled_clip) {
            let list = self.by_clip.entry(c).or_default();
            if list.last() != Some(&at) {
                list.push(at);
            }
        }
    }

    /// The events files that name any of `clips`; a file that could not be read refuses, as it may name one.
    pub fn files_naming(&self, clips: &BTreeSet<String>) -> Result<BTreeSet<&str>, VoiceError> {
        if clips.is_empty() {
            return Ok(BTreeSet::new());
        }
        if let Some((file, e)) = self.unreadable.first() {
            return Err(VoiceError(format!("{file}: {e}")));
        }
        Ok(clips.iter().filter_map(|c| self.by_clip.get(c)).flatten().map(|&i| self.files[i].as_str()).collect())
    }

    pub fn files(&self) -> &[String] {
        &self.files
    }

    pub fn clips(&self) -> usize {
        self.by_clip.len()
    }
}

/// Reads a clip that is not edited; `None` when the game does not have it.
pub type ReadClip<'a> = dyn Fn(&str) -> Result<Option<Vec<u8>>, String> + 'a;

/// `events` (a `.vsndevts_c`) with `vsnd_duration` of every event that names a clip in `edited` set to the
/// length of its longest clip; `None` when no byte changes. `read` gives the clips that are not edited.
pub fn update_durations<B: AsRef<[u8]>>(events: &[u8], edited: &BTreeMap<String, B>, read: &ReadClip<'_>) -> Result<Option<Vec<u8>>, VoiceError> {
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
                None => match read(c).map_err(|e| VoiceError(format!("{c}: {e}")))? {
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
        let read = |p: &str| Ok((p == "sounds/vo/c.vsnd_c").then(|| clip(1, 44100, -1)));
        let out = update_durations(&file, &edited, &read).unwrap().unwrap();
        let got: Vec<Option<f64>> = ["a_line", "b_line", "pool", "missing"].iter().map(|n| duration(&out, n)).collect();
        assert_eq!(got, [Some(0.5), Some(2.0), Some(1.0), Some(0.5)]);
    }

    #[test]
    fn nothing_changes_when_no_event_plays_an_edited_clip_or_its_length_is_the_same() {
        let file = events(vec![("a_line", event(one("sounds/vo/a.vsnd"), 0.5))]);
        let none = |_: &str| Ok(None);
        let other = BTreeMap::from([("sounds/vo/z.vsnd_c".to_string(), clip(1, 22050, -1))]);
        assert_eq!(update_durations(&file, &other, &none).unwrap(), None);
        let same = BTreeMap::from([("sounds/vo/a.vsnd_c".to_string(), clip(1, 22050, -1))]);
        assert_eq!(update_durations(&file, &same, &none).unwrap(), None);
    }

    #[test]
    fn a_clip_that_cannot_be_read_is_not_a_missing_clip() {
        let file = events(vec![("pool", event(pool(&["sounds/vo/a.vsnd", "sounds/vo/c.vsnd"]), 1.5))]);
        let edited = BTreeMap::from([("sounds/vo/a.vsnd_c".to_string(), clip(1, 22050, -1))]);
        let read = |_: &str| Err("archive is damaged".to_string());
        assert_eq!(update_durations(&file, &edited, &read).unwrap_err().0, "sounds/vo/c.vsnd_c: archive is damaged");
    }

    #[test]
    fn a_file_or_clip_that_cannot_be_read_is_an_error() {
        let file = events(vec![("a_line", event(one("sounds/vo/a.vsnd"), 1.5))]);
        let edited = BTreeMap::from([("sounds/vo/a.vsnd_c".to_string(), vec![1u8, 2, 3])]);
        assert!(update_durations(&file, &edited, &|_| Ok(None)).unwrap_err().0.starts_with("sounds/vo/a.vsnd_c: "));
        assert!(update_durations(&[0u8; 40], &edited, &|_| Ok(None)).unwrap_err().0.starts_with("cannot update its durations: "));
    }
}
