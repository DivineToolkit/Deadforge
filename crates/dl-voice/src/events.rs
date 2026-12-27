//! `vsnd_duration` of the events that play edited clips, set as the sound compiler sets it.

use std::collections::{BTreeMap, BTreeSet};

use s2_kv3::Value;
use s2_sound::{Sound, SoundEvents};
use s2_vpk::Layers;

use crate::{clip_key, VoiceError};

/// Which events files name each clip, over every `.vsndevts_c` of the merged view (mod over game).
#[derive(Debug, Default)]
pub struct EventsMap {
    files: Vec<String>,
    by_clip: BTreeMap<String, Vec<usize>>,
    unreadable: Vec<Unreadable>,
}

/// An events file whose durations cannot be updated.
#[derive(Debug)]
pub struct Unreadable {
    pub file: String,
    pub why: String,
    /// The clips it names; `None` when not even those can be read.
    clips: Option<BTreeSet<String>>,
}

/// Every sound path in an events file, read as leniently as possible.
fn clips_in(bytes: &[u8]) -> Option<BTreeSet<String>> {
    fn walk(v: &Value, out: &mut BTreeSet<String>) {
        match v {
            Value::String(s) if clip_key(s).ends_with(".vsnd_c") => drop(out.insert(clip_key(s))),
            Value::Array(items) => items.iter().for_each(|x| walk(x, out)),
            Value::Object(members) => members.iter().for_each(|(_, x)| walk(x, out)),
            _ => {}
        }
    }
    let doc = s2_resource::kv3::data_document(bytes, s2_kv3::DecodeOptions::lenient(None)).ok()?;
    let mut out = BTreeSet::new();
    walk(&doc.to_value(), &mut out);
    Some(out)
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
        let mut damaged = |why: String, clips| self.unreadable.push(Unreadable { file: path.to_string(), why, clips });
        let bytes = match bytes {
            Ok(b) => b,
            Err(e) => return damaged(e, None),
        };
        let file = match SoundEvents::parse(&bytes) {
            Ok(f) => f,
            Err(e) => return damaged(format!("cannot update its durations: {e}"), clips_in(&bytes)),
        };
        let at = self.files.len();
        self.files.push(path.to_string());
        for c in file.events().flat_map(|e| e.vsnd_files()).map(clip_key) {
            let list = self.by_clip.entry(c).or_default();
            if list.last() != Some(&at) {
                list.push(at);
            }
        }
    }

    /// The readable events files that name any of `clips`.
    pub fn files_naming(&self, clips: &BTreeSet<String>) -> BTreeSet<&str> {
        clips.iter().filter_map(|c| self.by_clip.get(&clip_key(c))).flatten().map(|&i| self.files[i].as_str()).collect()
    }

    /// The unreadable events files that name any of `clips`, or may name one.
    pub fn unreadable_naming<'a>(&'a self, clips: &'a BTreeSet<String>) -> impl Iterator<Item = &'a Unreadable> {
        self.unreadable.iter().filter(move |u| !clips.is_empty() && u.clips.as_ref().is_none_or(|named| clips.iter().any(|c| named.contains(&clip_key(c)))))
    }

    /// Rebuilds the events files that name any of `clips` for the clips in `edited`; refuses when one of them cannot be
    /// read or rebuilt.
    pub fn follow<B: AsRef<[u8]>>(&self, layers: &Layers, clips: &BTreeSet<String>, edited: &BTreeMap<String, B>) -> Result<Rebuilt, VoiceError> {
        if let Some(u) = self.unreadable_naming(clips).next() {
            let (of, how) =
                if layers.top().get(&u.file).is_some() { ("the open mod", " Repair that file in the mod, then try again.") } else { ("the game's files", "") };
            return Err(VoiceError(format!("{} in {of} is broken, so this voice change cannot be made. Nothing was changed.{how} ({})", u.file, u.why)));
        }
        self.files_naming(clips).into_iter().map(|f| rebuild(layers, f, edited).map(|now| (f.to_owned(), now))).collect()
    }

    /// The same for taking edits back, which nothing may stop: a file that cannot be rebuilt goes back to the original.
    /// Also gives those files.
    pub fn follow_back<B: AsRef<[u8]>>(&self, layers: &Layers, clips: &BTreeSet<String>, edited: &BTreeMap<String, B>) -> (Rebuilt, Vec<String>) {
        let mut left: Vec<String> = self.unreadable_naming(clips).map(|u| u.file.clone()).collect();
        let mut out: Rebuilt = left.iter().map(|f| (f.clone(), None)).collect();
        for f in self.files_naming(clips) {
            let now = rebuild(layers, f, edited).unwrap_or_else(|_| {
                left.push(f.to_owned());
                None
            });
            out.push((f.to_owned(), now));
        }
        (out, left)
    }

    pub fn files(&self) -> &[String] {
        &self.files
    }

    pub fn clips(&self) -> usize {
        self.by_clip.len()
    }
}

/// Events files by path, each rebuilt; `None` when the original will do.
pub type Rebuilt = Vec<(String, Option<Vec<u8>>)>;

/// The events file `file` built from its original bytes for the clips in `edited`.
fn rebuild<B: AsRef<[u8]>>(layers: &Layers, file: &str, edited: &BTreeMap<String, B>) -> Result<Option<Vec<u8>>, VoiceError> {
    let original = layers.read(file).map_err(|e| VoiceError(format!("{file}: {e}")))?;
    let read = |p: &str| if layers.contains(p) { layers.read(p).map(Some).map_err(|e| e.to_string()) } else { Ok(None) };
    update_durations(&original, edited, &read).map_err(|e| VoiceError(format!("{file}: {e}")))
}

/// Reads a clip that is not edited; `None` when the game does not have it.
pub type ReadClip<'a> = dyn Fn(&str) -> Result<Option<Vec<u8>>, String> + 'a;

/// `events` (a `.vsndevts_c`) with `vsnd_duration` of every event that names a clip in `edited` set to the
/// length of its longest clip; `None` when no byte changes. `read` gives the clips that are not edited.
pub fn update_durations<B: AsRef<[u8]>>(events: &[u8], edited: &BTreeMap<String, B>, read: &ReadClip<'_>) -> Result<Option<Vec<u8>>, VoiceError> {
    let err = |e: s2_sound::Error| VoiceError(format!("cannot update its durations: {e}"));
    let edited: BTreeMap<String, &B> = edited.iter().map(|(c, b)| (clip_key(c), b)).collect();
    let mut file = SoundEvents::parse(events).map_err(err)?;
    let touched: Vec<(String, Vec<String>)> = file
        .events()
        .map(|e| (e.name.to_owned(), e.vsnd_files().into_iter().map(clip_key).collect::<Vec<_>>()))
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
    use crate::testdata::{clip, events, torn_events};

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

    fn set(paths: &[&str]) -> BTreeSet<String> {
        paths.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn a_map_finds_every_file_that_names_a_clip_in_a_list_or_alone() {
        let mut m = EventsMap::default();
        m.add("mod.vsndevts_c", Ok(events(vec![("pool", event(pool(&["sounds/vo/a.vsnd", "sounds/vo/c.vsnd"]), 1.5))])));
        m.add("game.vsndevts_c", Ok(events(vec![("c", event(one("sounds/vo/c.vsnd"), 1.5)), ("d", event(one("sounds/vo/d.vsnd"), 1.5))])));
        let naming = |c: &str| m.files_naming(&set(&[c])).into_iter().collect::<Vec<_>>();
        assert_eq!(naming("sounds/vo/a.vsnd_c"), ["mod.vsndevts_c"]);
        assert_eq!(naming("sounds/vo/c.vsnd_c"), ["game.vsndevts_c", "mod.vsndevts_c"]);
        assert_eq!(naming("sounds/vo/d.vsnd_c"), ["game.vsndevts_c"]);
        assert!(naming("sounds/vo/z.vsnd_c").is_empty());
    }

    #[test]
    fn a_mod_events_file_stands_for_the_games() {
        let d = std::env::temp_dir().join(format!("df-events-map-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let archive = |name: &str, files: &[(&str, &str)]| {
            let files: Vec<(String, Vec<u8>)> = files.iter().map(|(p, c)| (p.to_string(), events(vec![("x", event(pool(&[c]), 1.5))]))).collect();
            s2_vpk::write_vpk(d.join(name), &files).unwrap();
            s2_vpk::VpkArchive::open(d.join(name)).unwrap()
        };
        let game = archive("game_dir.vpk", &[("s/one.vsndevts_c", "sounds/a.vsnd"), ("s/two.vsndevts_c", "sounds/b.vsnd")]);
        let top = archive("mod_dir.vpk", &[("s/one.vsndevts_c", "sounds/c.vsnd")]);
        let m = EventsMap::build(&Layers::new(top, Some(game)));
        let naming = |c: &str| m.files_naming(&set(&[c])).into_iter().map(str::to_string).collect::<Vec<_>>();
        assert!(naming("sounds/a.vsnd_c").is_empty());
        assert_eq!((naming("sounds/b.vsnd_c"), naming("sounds/c.vsnd_c")), (vec!["s/two.vsndevts_c".to_string()], vec!["s/one.vsndevts_c".to_string()]));
        drop(m);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn files_follow_an_edit_and_a_damaged_one_stops_only_a_new_edit() {
        let d = std::env::temp_dir().join(format!("df-events-follow-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let line = |c: &str| vec![("x", event(one(c), 1.5))];
        let files = [
            ("s/one.vsndevts_c", events(line("sounds/a.vsnd"))),
            ("s/torn.vsndevts_c", torn_events(line("sounds/b.vsnd"))),
            ("sounds/a.vsnd_c", clip(1, 44100, -1)),
        ];
        s2_vpk::write_vpk(d.join("mod_dir.vpk"), &files.map(|(p, b)| (p.to_string(), b))).unwrap();
        let layers = Layers::new(s2_vpk::VpkArchive::open(d.join("mod_dir.vpk")).unwrap(), None);
        let m = EventsMap::build(&layers);
        let edited = BTreeMap::from([("sounds/a.vsnd_c".to_string(), clip(1, 22050, -1))]);
        let made = m.follow(&layers, &set(&["sounds/a.vsnd_c"]), &edited).unwrap();
        assert_eq!((made.len(), made[0].0.as_str(), duration(made[0].1.as_ref().unwrap(), "x")), (1, "s/one.vsndevts_c", Some(0.5)));
        let both = set(&["sounds/a.vsnd_c", "sounds/b.vsnd_c"]);
        let why = m.follow(&layers, &both, &edited).unwrap_err().0;
        assert!(why.starts_with("s/torn.vsndevts_c in the open mod is broken") && why.contains("Repair that file"), "{why}");
        let torn = ("s/torn.vsndevts_c".to_string(), None);
        assert_eq!(m.follow_back(&layers, &both, &edited), (vec![torn, made[0].clone()], vec!["s/torn.vsndevts_c".to_string()]));
        // An edited clip that is no clip: the file goes back to the original.
        let broken = BTreeMap::from([("sounds/a.vsnd_c".to_string(), vec![1u8])]);
        assert!(m.follow(&layers, &set(&["sounds/a.vsnd_c"]), &broken).unwrap_err().0.starts_with("s/one.vsndevts_c: sounds/a.vsnd_c: "));
        let back = m.follow_back(&layers, &set(&["sounds/a.vsnd_c"]), &broken);
        assert_eq!(back, (vec![("s/one.vsndevts_c".to_string(), None)], vec!["s/one.vsndevts_c".to_string()]));
        drop(layers);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_damaged_file_stands_in_the_way_of_the_clips_it_names_only() {
        let mut m = EventsMap::default();
        let torn = torn_events(vec![("pool", event(pool(&["Sounds/vo/a.vsnd", "sounds/vo/b.vsnd"]), 1.5))]);
        assert!(SoundEvents::parse(&torn).is_err());
        m.add("torn.vsndevts_c", Ok(torn));
        let blocks = |m: &EventsMap, c: &str| m.unreadable_naming(&set(&[c])).map(|u| u.file.clone()).collect::<Vec<_>>();
        assert_eq!(blocks(&m, "sounds/vo/a.vsnd_c"), ["torn.vsndevts_c"]);
        assert_eq!(blocks(&m, "sounds/vo/b.vsnd_c"), ["torn.vsndevts_c"]);
        assert!(blocks(&m, "sounds/vo/z.vsnd_c").is_empty());
        m.add("noise.vsndevts_c", Ok(vec![0; 40]));
        m.add("lost.vsndevts_c", Err("archive is damaged".into()));
        assert_eq!(blocks(&m, "sounds/vo/z.vsnd_c"), ["noise.vsndevts_c", "lost.vsndevts_c"]);
        assert_eq!(m.unreadable_naming(&set(&[])).count(), 0);
    }

    #[test]
    fn a_clip_is_the_same_clip_in_any_spelling() {
        let file = events(vec![("a_line", event(one("Sounds\\VO\\A.vsnd"), 1.5))]);
        let mut m = EventsMap::default();
        m.add("x.vsndevts_c", Ok(file.clone()));
        for c in ["sounds/vo/a.vsnd_c", "SOUNDS/vo/A.vsnd_c"] {
            assert_eq!(m.files_naming(&set(&[c])).len(), 1);
            let edited = BTreeMap::from([(c.to_string(), clip(1, 22050, -1))]);
            let out = update_durations(&file, &edited, &|_| Ok(None)).unwrap().unwrap();
            assert_eq!(duration(&out, "a_line"), Some(0.5));
        }
    }
}
