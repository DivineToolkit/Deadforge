//! Voiceline index for Deadlock.
//!
//! Every voice event lives in `soundevents/vo/*.vsndevts_c` (binary KV3: event name
//! -> `vsnd_files`, `context_name`, `vsnd_duration`, ...). Each clip is a
//! `.vsnd_c` with an MP3 appended, which a browser `<audio>` can play directly.
//!
//! The index is built on `s2-vpk`.

mod audio;
mod events;
mod page;
mod plan;
#[cfg(test)]
mod testdata;
/// Game files made by hand, for the tests of the crates that use this one.
#[cfg(all(feature = "testdata", not(test)))]
#[expect(clippy::unwrap_used, reason = "hand-made test files")]
pub mod testdata;
pub use audio::{clip_mp3, load_audio, mint_clip, mint_silent, prepare, silent_mp3, Prepared};
pub use events::{update_durations, EventsMap, Rebuilt};
pub use page::{AlsoTouched, LineTakes, Touched, VoiceInfo, VoicePage};
pub use plan::{mint_plan, mint_silence, Minted, NewClips};

use std::collections::BTreeMap;

use s2_kv3::Value;
use s2_vpk::{Layers, Origin};
use serde::{Deserialize, Serialize};

/// One voice event.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VoiceLine {
    /// Event name, e.g. `bebop_self_ultimate_cast_01_hero_3d`.
    pub event: String,
    /// Speaker codename (`bebop`), if known.
    pub hero: Option<String>,
    /// Readable text from the event name: `self ultimate cast`.
    pub label: String,
    /// Who the line is about: `self`, `ally`, `enemy` or `other`.
    pub perspective: String,
    /// Broad kind: `ultimate`, `kill`, `death`, ... or `other`.
    pub category: String,
    /// What the line is about, for the tree view: `power1`..`power4` for a
    /// hero's abilities (`upgrade power1`, `use power1`, `ping use ability1`),
    /// else the same as `category`.
    pub group: String,
    /// Second tree level inside a group, or empty. Pings have one: `abilities`,
    /// `items`, `lanes`, `enemies`, `allies`, `chat`, `commands`.
    pub sub: String,
    /// The label without take numbers (`use power1 09 ability` -> `use power1 ability`):
    /// lines with the same topic are the same kind of line.
    pub topic: String,
    /// Compiled clip paths (`.vsnd_c`). More than one means a random pool.
    pub clips: Vec<String>,
    /// Length in seconds, if the event records it.
    pub duration: Option<f64>,
    /// The `.vsndevts_c` file this event came from.
    pub source: String,
    /// `mod` if the event file or any of its clips is in the opened VPK,
    /// `game` if everything was filled in from the game VPK.
    pub origin: String,
}

/// Search filter. Empty/None fields match everything.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct VoiceFilter {
    pub hero: Option<String>,
    pub category: Option<String>,
    pub perspective: Option<String>,
    pub group: Option<String>,
    pub sub: Option<String>,
    pub topic: Option<String>,
    /// Only lines with an edited clip: `any`, `replaced` or `muted`. The caller
    /// fills `edited_clips` / `muted_clips` (not sent by the UI).
    pub edited: Option<String>,
    #[serde(skip)]
    pub edited_clips: std::sync::Arc<std::collections::BTreeSet<String>>,
    #[serde(skip)]
    pub muted_clips: std::sync::Arc<std::collections::BTreeSet<String>>,
    /// `mod` or `game`.
    pub origin: Option<String>,
    /// Every word must appear in the event name, label, hero or a clip path.
    pub text: String,
    /// What else a word of `text` may stand for, both in small letters: "holliday" is "astro" in the files.
    pub spellings: BTreeMap<String, Vec<String>>,
    pub min_duration: Option<f64>,
    pub max_duration: Option<f64>,
    /// Only events that have at least one clip.
    pub only_with_clips: bool,
}

impl VoiceFilter {
    /// Whether `hay` has the word, as it was typed or in another spelling.
    fn finds(&self, hay: &str, word: &str) -> bool {
        hay.contains(word) || self.spellings.get(word).is_some_and(|all| all.iter().any(|s| hay.contains(s.as_str())))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Facet {
    pub id: String,
    pub count: usize,
}

/// What a UI needs to build its filter widgets.
#[derive(Debug, Clone, Serialize)]
pub struct Facets {
    pub total: usize,
    pub heroes: Vec<Facet>,
    pub categories: Vec<Facet>,
    /// Groups in display order: power1..powerN first, then the other kinds.
    pub groups: Vec<Facet>,
    pub perspectives: Vec<Facet>,
    pub origins: Vec<Facet>,
    pub max_duration: f64,
}

pub struct VoiceIndex {
    lines: Vec<VoiceLine>,
    /// Lowercased search text per line (same order as `lines`).
    haystack: Vec<String>,
}

#[derive(Debug)]
pub struct VoiceError(pub String);
impl std::fmt::Display for VoiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for VoiceError {}

impl VoiceIndex {
    /// Read every VO soundevents file in the merged view (mod over game). A mod
    /// file replaces the game's file of the same path, as the game does. A file
    /// that fails to decode is skipped, not fatal.
    pub fn build(layers: &Layers) -> Result<Self, VoiceError> {
        Self::build_telling(layers, |_, _, _| Ok(()))
    }

    /// [`Self::build`], telling `step` of each file before it is read and once after the last; its error stops the work.
    pub fn build_telling<E: From<VoiceError>>(layers: &Layers, step: impl Fn(usize, usize, &str) -> Result<(), E>) -> Result<Self, E> {
        let events = dl_data::newest().paths.voice.events.as_str();
        let mut files: Vec<&str> = layers.entries().map(|(_, e)| e.path()).filter(|p| p.starts_with(events) && p.ends_with(".vsndevts_c")).collect();
        files.sort_unstable();
        if files.is_empty() {
            let why = if layers.has_base() {
                "Neither your mod nor the linked game has voicelines. Link the game's pak01_dir.vpk in the VPK Browser."
            } else {
                "No game is linked, so there are no voicelines to show. Link the game VPK in the VPK Browser."
            };
            return Err(VoiceError(why.into()).into());
        }
        let mut lines = Vec::new();
        for (i, f) in files.iter().enumerate() {
            step(i, files.len(), f)?;
            let Some(file_origin) = layers.origin(f) else { continue };
            let Ok(bytes) = layers.read(f) else { continue };
            let mut found = lines_from_soundevents(&bytes, f);
            for l in &mut found {
                l.origin = origin_of(file_origin, &l.clips, layers).as_str().to_string();
            }
            lines.extend(found);
        }
        step(files.len(), files.len(), "")?;
        lines.sort_by(|a, b| a.hero.cmp(&b.hero).then_with(|| a.event.cmp(&b.event)));
        Ok(Self::from_lines(lines))
    }

    pub fn from_lines(mut lines: Vec<VoiceLine>) -> Self {
        let heroes: Vec<String> = {
            let set: std::collections::BTreeSet<&str> = lines.iter().filter_map(|l| l.hero.as_deref()).collect();
            set.into_iter().map(str::to_owned).collect()
        };
        for l in lines.iter_mut().filter(|l| l.sub.is_empty()) {
            // Only once: a scoped copy (`only_heroes`) knows fewer heroes.
            l.sub = sub_of(&l.group, &l.topic, &heroes);
        }
        let haystack =
            lines.iter().map(|l| format!("{} {} {} {}", l.event, l.label, l.hero.as_deref().unwrap_or(""), l.clips.join(" ")).to_lowercase()).collect();
        Self { lines, haystack }
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
    pub fn lines(&self) -> &[VoiceLine] {
        &self.lines
    }

    /// Hero codenames that have at least one event, sorted.
    pub fn heroes(&self) -> Vec<String> {
        let set: std::collections::BTreeSet<&str> = self.lines.iter().filter_map(|l| l.hero.as_deref()).collect();
        set.into_iter().map(str::to_owned).collect()
    }

    /// A copy holding only the events of the given heroes (or `NO_HERO`).
    pub fn only_heroes(&self, heroes: &[String]) -> VoiceIndex {
        let lines = self.lines.iter().filter(|l| heroes.iter().any(|h| h == l.speaker())).cloned().collect();
        Self::from_lines(lines)
    }

    /// Speakers that are no playable hero and have a clip `own` says is the mod's.
    pub fn other_speakers(&self, playable: &[String], own: impl Fn(&str) -> bool) -> Vec<String> {
        let lines = self.lines.iter().filter(|l| !playable.iter().any(|h| h == l.speaker()));
        let set: std::collections::BTreeSet<&str> = lines.filter(|l| l.clips.iter().any(|c| own(c))).map(VoiceLine::speaker).collect();
        set.into_iter().map(str::to_owned).collect()
    }

    pub fn facets(&self) -> Facets {
        fn tally<'a>(it: impl Iterator<Item = &'a str>) -> Vec<Facet> {
            let mut m: BTreeMap<&str, usize> = BTreeMap::new();
            for s in it {
                *m.entry(s).or_default() += 1;
            }
            m.into_iter().map(|(id, count)| Facet { id: id.to_string(), count }).collect()
        }
        Facets {
            total: self.lines.len(),
            heroes: tally(self.lines.iter().map(|l| l.speaker())),
            categories: tally(self.lines.iter().map(|l| l.category.as_str())),
            groups: order_groups(tally(self.lines.iter().map(|l| l.group.as_str()))),
            perspectives: tally(self.lines.iter().map(|l| l.perspective.as_str())),
            origins: tally(self.lines.iter().map(|l| l.origin.as_str())),
            max_duration: self.lines.iter().filter_map(|l| l.duration).fold(0.0, f64::max),
        }
    }

    /// Lines matching the filter, in index order.
    pub fn search<'a>(&'a self, f: &VoiceFilter) -> impl Iterator<Item = &'a VoiceLine> + 'a {
        // `-word` leaves out lines that have the word; other words must all be there.
        let (not, words): (Vec<String>, Vec<String>) = f.text.split_whitespace().map(str::to_lowercase).filter(|w| w != "-").partition(|w| w.starts_with('-'));
        let not: Vec<String> = not.into_iter().map(|w| w[1..].to_string()).collect();
        let f = f.clone();
        self.lines.iter().zip(self.haystack.iter()).filter_map(move |(l, hay)| {
            if let Some(h) = &f.hero {
                if l.speaker() != h {
                    return None;
                }
            }
            if f.category.as_ref().is_some_and(|c| &l.category != c) {
                return None;
            }
            if f.group.as_ref().is_some_and(|g| &l.group != g) {
                return None;
            }
            if f.topic.as_ref().is_some_and(|t| &l.topic != t) {
                return None;
            }
            if f.sub.as_ref().is_some_and(|t| &l.sub != t) {
                return None;
            }
            if let Some(e) = f.edited.as_deref() {
                let hit = |c: &String| match e {
                    "muted" => f.muted_clips.contains(c),
                    "replaced" => f.edited_clips.contains(c) && !f.muted_clips.contains(c),
                    _ => f.edited_clips.contains(c),
                };
                if !l.clips.iter().any(hit) {
                    return None;
                }
            }
            if f.perspective.as_ref().is_some_and(|p| &l.perspective != p) {
                return None;
            }
            if f.origin.as_ref().is_some_and(|o| &l.origin != o) {
                return None;
            }
            if f.only_with_clips && l.clips.is_empty() {
                return None;
            }
            if f.min_duration.is_some() || f.max_duration.is_some() {
                let d = l.duration?; // unknown length cannot satisfy a length filter
                if f.min_duration.is_some_and(|m| d < m) || f.max_duration.is_some_and(|m| d > m) {
                    return None;
                }
            }
            if words.iter().any(|w| !f.finds(hay, w)) || not.iter().any(|w| f.finds(hay, w)) {
                return None;
            }
            Some(l)
        })
    }
}

/// One branch of the tree view: a group, its subtrees, and the topics inside.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TreeGroup {
    pub id: String,
    pub count: usize,
    /// Subtrees in display order. A group without subtrees has one, with an empty id.
    pub subs: Vec<TreeSub>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TreeSub {
    pub id: String,
    pub count: usize,
    /// Topics, most lines first.
    pub topics: Vec<Facet>,
}

/// Ping subtrees, in display order.
pub const PING_SUBS: &[&str] = &["abilities", "items", "lanes", "enemies", "allies", "commands", "chat"];

impl VoiceIndex {
    /// Lines that pass `f`, as group -> subtree -> topic counts (for the tree view).
    pub fn tree(&self, f: &VoiceFilter) -> Vec<TreeGroup> {
        type Topics<'a> = BTreeMap<&'a str, usize>;
        let mut m: BTreeMap<&str, BTreeMap<&str, Topics>> = BTreeMap::new();
        for l in self.search(f) {
            *m.entry(l.group.as_str()).or_default().entry(l.sub.as_str()).or_default().entry(l.topic.as_str()).or_default() += 1;
        }
        let total = |subs: &BTreeMap<&str, Topics>| subs.values().flat_map(|t| t.values()).sum::<usize>();
        let groups = order_groups(m.iter().map(|(g, s)| Facet { id: g.to_string(), count: total(s) }).collect());
        groups
            .into_iter()
            .map(|g| {
                let mut subs: Vec<TreeSub> = m[g.id.as_str()]
                    .iter()
                    .map(|(sid, t)| {
                        let mut topics: Vec<Facet> = t.iter().map(|(t, c)| Facet { id: t.to_string(), count: *c }).collect();
                        topics.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.id.cmp(&b.id)));
                        TreeSub { id: sid.to_string(), count: topics.iter().map(|t| t.count).sum(), topics }
                    })
                    .collect();
                let pos = |id: &str| PING_SUBS.iter().position(|p| *p == id).unwrap_or(usize::MAX);
                subs.sort_by_key(|s| (pos(&s.id), s.id.clone()));
                TreeGroup { id: g.id, count: g.count, subs }
            })
            .collect()
    }

    /// Lines that pass `f`, each with its clips (for spreading files over a branch).
    pub fn lines_matching(&self, f: &VoiceFilter) -> Vec<&VoiceLine> {
        self.search(f).collect()
    }

    /// Every clip of every line that passes `f` (deduplicated, sorted).
    pub fn clips_matching(&self, f: &VoiceFilter) -> Vec<String> {
        let set: std::collections::BTreeSet<&str> = self.search(f).flat_map(|l| l.clips.iter().map(String::as_str)).collect();
        set.into_iter().map(str::to_owned).collect()
    }
}

/// power1, power2, ... first (by number), then pings, then the rest by name.
fn order_groups(mut g: Vec<Facet>) -> Vec<Facet> {
    let key = |id: &str| match id.strip_prefix("power").and_then(|n| n.parse::<u32>().ok()) {
        Some(n) => (0, n, String::new()),
        None if id == "ping" => (1, 0, String::new()),
        None => (2, 0, id.to_string()),
    };
    g.sort_by_key(|f| key(&f.id));
    g
}

/// `ping` for ping lines, `power3` if the label names an ability slot (`power3`,
/// `ability3`), else the category.
pub fn group_of(label: &str, category: &str) -> String {
    if label.split_whitespace().next() == Some("ping") {
        return "ping".into();
    }
    for w in label.split_whitespace() {
        for p in ["power", "ability"] {
            if let Some(n) = w.strip_prefix(p) {
                if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) {
                    return format!("power{}", n.trim_start_matches('0'));
                }
            }
        }
    }
    category.to_string()
}

/// The label without standalone numbers: `use power1 09 ability` -> `use power1 ability`.
/// Pings also lose the `ping` word around them: `ping careful haze ping` -> `careful haze`.
pub fn topic_of(label: &str) -> String {
    let mut t: Vec<&str> = label.split_whitespace().filter(|w| !w.bytes().all(|b| b.is_ascii_digit())).collect();
    if t.first() == Some(&"ping") && t.len() > 1 {
        t.remove(0);
        if t.last() == Some(&"ping") && t.len() > 1 {
            t.pop();
        }
    }
    if t.is_empty() {
        label.to_string()
    } else {
        t.join(" ")
    }
}

/// Subtree of a line inside its group (pings only; empty for the rest).
/// `heroes` are the known hero codenames, to tell enemy/ally pings that name one.
pub fn sub_of(group: &str, topic: &str, heroes: &[String]) -> String {
    if group != "ping" {
        return String::new();
    }
    let w: Vec<&str> = topic.split_whitespace().collect();
    let has = |x: &str| w.contains(&x);
    let starts = |x: &str| topic.starts_with(x);
    let names_hero = w.iter().any(|t| heroes.iter().any(|h| h == t));
    let sub = if w.iter().any(|t| t.starts_with("ability") && t.len() > 7) || starts("ult ready") || starts("heal ready") {
        "abilities"
    } else if has("item") || has("items") || has("buys") || has("ready") || starts("use ") {
        "items"
    } else if has("yellow") || has("blue") || has("green") {
        "lanes"
    } else if starts("with ") || starts("can heal") || starts("check on") {
        "allies"
    } else if ["pre game", "post game", "good game", "good job", "thank you", "sorry", "welcome", "affermative", "negative", "nevermind", "be back soon"]
        .iter()
        .any(|p| topic == *p || starts(p))
    {
        "chat"
    } else if names_hero || ["careful", "see", "missing", "dead", "flying", "enemy", "behind", "danger", "watch"].iter().any(|x| has(x)) {
        "enemies"
    } else {
        "commands"
    };
    sub.into()
}

/// Deal `files` sound files out over the clips of `lines` (each line = its
/// takes) in shuffled order, like dealing from a shuffled deck: every file is
/// used before any file is used again, so each one ends up used about equally,
/// and a line's takes get different files when there are enough files. A clip
/// that appears in more than one line gets one file. Returns (clip, file index).
pub fn spread_files(lines: &[Vec<String>], files: usize, seed: u64) -> Vec<(String, usize)> {
    let mut rng = seed | 1;
    let mut next = move |n: usize| {
        // xorshift64*: small, and good enough for shuffling a deck
        rng ^= rng >> 12;
        rng ^= rng << 25;
        rng ^= rng >> 27;
        (rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    };
    let mut out = Vec::new();
    if files == 0 {
        return out;
    }
    let mut deck: Vec<usize> = Vec::new();
    let mut last: Option<usize> = None;
    let mut seen = std::collections::BTreeSet::new();
    let shuffle = |deck: &mut Vec<usize>, last: Option<usize>, next: &mut dyn FnMut(usize) -> usize| {
        *deck = (0..files).collect();
        for i in (1..files).rev() {
            deck.swap(i, next(i + 1));
        }
        // the new deck is dealt from the end: do not start with the file just dealt
        if files > 1 && deck.last().copied() == last {
            deck.swap(files - 1, 0);
        }
    };
    let mut order: Vec<usize> = (0..lines.len()).collect();
    for i in (1..order.len()).rev() {
        order.swap(i, next(i + 1));
    }
    for li in order {
        let mut used_here: Vec<usize> = Vec::new();
        for clip in &lines[li] {
            if !seen.insert(clip.clone()) {
                continue;
            }
            if deck.is_empty() {
                shuffle(&mut deck, last, &mut next);
            }
            // prefer a file this line does not have yet (search the deck from its end)
            let pick = (0..deck.len()).rev().find(|&i| !used_here.contains(&deck[i])).unwrap_or(deck.len() - 1);
            let f = deck.remove(pick);
            used_here.push(f);
            last = Some(f);
            out.push((clip.clone(), f));
        }
    }
    out
}

/// The speaker of lines no hero says.
pub const NO_HERO: &str = "(none)";

impl VoiceLine {
    /// The hero's code name, or [`NO_HERO`].
    pub fn speaker(&self) -> &str {
        self.hero.as_deref().unwrap_or(NO_HERO)
    }
}

/// Which heroes a mod is for, judged from its own file paths: a folder named
/// after a hero (`models/heroes_staging/astro/...`, `sounds/vo/astro/...`) or a
/// hero voice file (`generated_vo_hero_astro.vsndevts_c`). Only names in `known`
/// count, so ordinary folder names are not mistaken for heroes.
pub fn detect_heroes<'a>(paths: impl Iterator<Item = &'a str>, known: &[String]) -> Vec<String> {
    let mut found = std::collections::BTreeSet::new();
    for p in paths {
        let mut parts: Vec<&str> = p.split('/').collect();
        parts.pop(); // file name: only the voice-file rule below looks at it
        if let Some(h) = hero_from_vo_entry(p) {
            if known.contains(&h) {
                found.insert(h);
            }
        }
        for seg in parts {
            let seg = seg.to_lowercase();
            if known.contains(&seg) {
                found.insert(seg);
            }
        }
    }
    found.into_iter().collect()
}

/// Events of one `.vsndevts_c` file.
pub fn lines_from_soundevents(bytes: &[u8], source: &str) -> Vec<VoiceLine> {
    let Some(root) = s2_resource::kv3::data_document(bytes, s2_kv3::DecodeOptions::lenient(None)).ok().map(|d| d.to_value()) else {
        return Vec::new();
    };
    let Value::Object(pairs) = &root else { return Vec::new() };
    let file_hero = hero_from_vo_entry(source);
    let mut out = Vec::new();
    for (name, event) in pairs {
        if name == "base" {
            continue; // shared template, not an event
        }
        let hero = event
            .get("context_name")
            .and_then(Value::as_str)
            .map(|c| c.strip_prefix("hero_").unwrap_or(c))
            .filter(|c| !c.is_empty())
            .map(str::to_owned)
            .or_else(|| file_hero.clone());
        let clips: Vec<String> = match event.get("vsnd_files") {
            Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).map(compiled_clip).collect(),
            Some(Value::String(s)) => vec![compiled_clip(s)],
            _ => Vec::new(),
        };
        let label = pretty_label(name, hero.as_deref());
        let category = category_of(&label);
        out.push(VoiceLine {
            perspective: perspective_of(&label).to_string(),
            category: category.to_string(),
            group: group_of(&label, category),
            sub: String::new(), // `VoiceIndex::from_lines` fills it in
            topic: topic_of(&label),
            label,
            duration: event.get("vsnd_duration").and_then(Value::as_f64),
            hero,
            clips,
            event: name.clone(),
            source: source.to_string(),
            origin: Origin::Mod.as_str().to_string(), // `build` sets the real one
        });
    }
    out
}

/// An event is the mod's if its event file or any of its clips comes from the mod.
fn origin_of(file_origin: Origin, clips: &[String], layers: &Layers) -> Origin {
    if file_origin == Origin::Mod || clips.iter().any(|c| layers.origin(c) == Some(Origin::Mod)) {
        Origin::Mod
    } else {
        Origin::Game
    }
}

/// `sounds/vo/x.vsnd` -> `sounds/vo/x.vsnd_c`.
fn compiled_clip(p: &str) -> String {
    if p.ends_with("_c") {
        p.to_string()
    } else {
        format!("{p}_c")
    }
}

/// How clips are compared: the game looks files up without case and takes either slash.
fn clip_key(p: &str) -> String {
    compiled_clip(&p.to_ascii_lowercase().replace('\\', "/"))
}

fn hero_from_vo_entry(entry: &str) -> Option<String> {
    let stem = entry.rsplit('/').next()?.strip_suffix(".vsndevts_c")?;
    stem.strip_prefix(dl_data::newest().paths.voice.hero_events.as_str()).map(str::to_owned)
}

/// `bebop_ally_atlas_killed_in_lane_01_hero_3d` (hero `bebop`) -> `ally atlas killed in lane`.
pub fn pretty_label(event: &str, hero: Option<&str>) -> String {
    let mut s = event;
    if let Some(h) = hero {
        if let Some(rest) = s.strip_prefix(h) {
            s = rest.trim_start_matches('_');
        }
    }
    for suffix in ["_hero_3d", "_hero_2d", "_3d", "_2d"] {
        if let Some(rest) = s.strip_suffix(suffix) {
            s = rest;
            break;
        }
    }
    while let Some((head, tail)) = s.rsplit_once('_') {
        if tail == "alt" || (!tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit())) {
            s = head;
        } else {
            break;
        }
    }
    s.replace('_', " ").trim().to_owned()
}

pub fn perspective_of(label: &str) -> &'static str {
    match label.split_whitespace().next() {
        Some("self") => "self",
        Some("ally") => "ally",
        Some("enemy") => "enemy",
        _ => "other",
    }
}

/// Broad kind from words in the label. First matching rule wins.
pub fn category_of(label: &str) -> &'static str {
    const RULES: &[(&str, &[&str])] = &[
        ("ultimate", &["ultimate", "ult"]),
        ("death", &["death", "died", "dying", "respawn"]),
        ("kill", &["kill", "killed", "killing", "streak", "multikill", "assist"]),
        ("pain", &["pain", "hurt", "damage", "wounded", "lowhealth", "low_health"]),
        ("melee", &["melee"]),
        ("effort", &["effort", "efforts", "snarl"]),
        ("taunt", &["taunt", "gloat", "laugh", "emote", "boast", "joke"]),
        ("ability", &["ability", "cast", "ready", "cooldown"]),
        ("objective", &["objective", "urn", "soul", "shrine", "guardian", "walker", "patron", "mid", "boss", "rejuv", "sinner"]),
        ("chat", &["ping", "request", "help", "retreat", "push", "attack", "defend", "group", "careful", "danger", "thanks", "sorry", "yes", "no"]),
    ];
    let words: Vec<&str> = label.split_whitespace().collect();
    for (cat, keys) in RULES {
        if words.iter().any(|w| keys.contains(w)) {
            return cat;
        }
    }
    "other"
}

#[cfg(test)]
mod tests {
    use super::*;

    use s2_kv3::{Compression, Document, Guid, Header, Node, Version};

    // The DATA block of a soundevents file; `typed` adds a typed list of that many items.
    fn data_block(events: Vec<(String, Value)>, typed: Option<usize>) -> Vec<u8> {
        let header = Header { version: Version::V4, format: Guid([0; 16]), compression: Compression::None, dict_id: 0 };
        let mut root = Node::from_value(&Value::Object(events), Version::V4).unwrap();
        if let (Some(items), s2_kv3::Val::Object(m)) = (typed, &mut root.value) {
            let list = s2_kv3::Typed { elem: s2_kv3::WireType::True, flag: None, items: vec![s2_kv3::Val::None; items] };
            m.push(("m_extra".into(), Node::new(s2_kv3::WireType::ArrayTypedByteLength, s2_kv3::Val::Typed(list))));
        }
        Document::new(header, root).encode().unwrap()
    }

    // A compiled soundevents file: header, one DATA block.
    fn compiled(data: Vec<u8>) -> Vec<u8> {
        let mut out = ((28 + data.len()) as u32).to_le_bytes().to_vec();
        out.extend_from_slice(&12u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&8u32.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(b"DATA");
        out.extend_from_slice(&8u32.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&data);
        out
    }

    fn soundevents(events: Vec<(String, Value)>) -> Vec<u8> {
        compiled(data_block(events, None))
    }

    fn event(context: Option<&str>, files: &[&str]) -> Value {
        let mut fields = vec![
            ("vsnd_files".to_string(), Value::Array(files.iter().map(|f| Value::String((*f).into())).collect())),
            ("vsnd_duration".to_string(), Value::Double(1.5)),
        ];
        if let Some(c) = context {
            fields.push(("context_name".to_string(), Value::String(c.into())));
        }
        Value::Object(fields)
    }

    // A file from the installed game; `None` (no install) skips the test, any other failure panics.
    fn game_file(path: &str) -> Option<Vec<u8>> {
        let corpus = s2_testkit::Corpus::open()?;
        let archive = corpus.install().game_vpk();
        let vpk = s2_vpk::VpkArchive::open(&archive).unwrap_or_else(|e| panic!("cannot open {}: {e}", archive.display()));
        let entry = vpk.get(path).unwrap_or_else(|| panic!("{path} not found in {}", archive.display()));
        Some(vpk.read(entry).unwrap_or_else(|e| panic!("cannot read {path} from {}: {e}", archive.display())))
    }

    fn line(event: &str, hero: &str, dur: Option<f64>, clips: &[&str]) -> VoiceLine {
        let label = pretty_label(event, Some(hero));
        VoiceLine {
            event: event.into(),
            hero: Some(hero.into()),
            perspective: perspective_of(&label).into(),
            category: category_of(&label).into(),
            group: group_of(&label, category_of(&label)),
            sub: String::new(),
            topic: topic_of(&label),
            label,
            clips: clips.iter().map(|s| s.to_string()).collect(),
            duration: dur,
            source: "x".into(),
            origin: "game".into(),
        }
    }

    #[test]
    fn labels_drop_hero_suffix_and_take_number() {
        assert_eq!(pretty_label("bebop_ally_atlas_killed_in_lane_01_hero_3d", Some("bebop")), "ally atlas killed in lane");
        assert_eq!(pretty_label("bebop_ally_warden_killed_in_lane_01_alt_01_hero_3d", Some("bebop")), "ally warden killed in lane");
        assert_eq!(pretty_label("atlas_self_death_05_hero_3d", Some("atlas")), "self death");
        assert_eq!(pretty_label("announcer_welcome", None), "announcer welcome");
    }

    #[test]
    fn perspective_and_category() {
        assert_eq!(perspective_of("ally atlas killed in lane"), "ally");
        assert_eq!(perspective_of("self ultimate cast"), "self");
        assert_eq!(perspective_of("round start"), "other");
        assert_eq!(category_of("self ultimate cast"), "ultimate");
        assert_eq!(category_of("self death"), "death");
        assert_eq!(category_of("ally atlas killed in lane"), "kill");
        assert_eq!(category_of("zzz"), "other");
    }

    #[test]
    fn filters_combine() {
        let idx = VoiceIndex::from_lines(vec![
            line("bebop_self_ultimate_cast_01_hero_3d", "bebop", Some(2.5), &["sounds/vo/bebop/ult_01.vsnd_c"]),
            line("bebop_self_death_01_hero_3d", "bebop", Some(1.0), &["sounds/vo/bebop/death_01.vsnd_c"]),
            line("atlas_self_death_01_hero_3d", "atlas", None, &[]),
            line("atlas_ally_bebop_killed_in_lane_01_hero_3d", "atlas", Some(3.2), &["sounds/vo/atlas/k.vsnd_c"]),
        ]);
        let n = |f: VoiceFilter| idx.search(&f).count();
        assert_eq!(n(VoiceFilter::default()), 4);
        assert_eq!(n(VoiceFilter { hero: Some("bebop".into()), ..Default::default() }), 2);
        assert_eq!(n(VoiceFilter { category: Some("death".into()), ..Default::default() }), 2);
        assert_eq!(n(VoiceFilter { perspective: Some("ally".into()), ..Default::default() }), 1);
        assert_eq!(n(VoiceFilter { text: "BEBOP death".into(), ..Default::default() }), 1);
        assert_eq!(n(VoiceFilter { text: "ult_01".into(), ..Default::default() }), 1); // clip path text
        assert_eq!(n(VoiceFilter { min_duration: Some(2.0), ..Default::default() }), 2);
        assert_eq!(n(VoiceFilter { max_duration: Some(1.5), ..Default::default() }), 1);
        // unknown length never passes a length filter
        assert_eq!(n(VoiceFilter { min_duration: Some(0.0), ..Default::default() }), 3);
        assert_eq!(n(VoiceFilter { only_with_clips: true, ..Default::default() }), 3);
        assert_eq!(n(VoiceFilter { hero: Some("atlas".into()), text: "nothing like this".into(), ..Default::default() }), 0);
    }

    #[test]
    fn origin_filter_and_facets() {
        let mut modded = line("a_self_death_01", "a", Some(1.0), &[]);
        modded.origin = "mod".into();
        let idx = VoiceIndex::from_lines(vec![modded, line("a_self_death_02", "a", Some(1.0), &[]), line("b_self_death_01", "b", Some(1.0), &[])]);
        let n = |o: Option<&str>| idx.search(&VoiceFilter { origin: o.map(str::to_string), ..Default::default() }).count();
        assert_eq!(n(None), 3);
        assert_eq!(n(Some("mod")), 1);
        assert_eq!(n(Some("game")), 2);
        let f = idx.facets();
        assert_eq!(f.origins, vec![Facet { id: "game".into(), count: 2 }, Facet { id: "mod".into(), count: 1 }]);
    }

    #[test]
    fn detects_heroes_from_mod_paths() {
        let known: Vec<String> = ["astro", "bebop", "atlas"].iter().map(|s| s.to_string()).collect();
        let paths = [
            "models/heroes_staging/astro/astro.vmdl_c",
            "models/heroes_staging/astro/materials/m.vmat_c",
            "materials/tools/bebop_not_a_folder.vmat_c", // file name only: not a hero
            "soundevents/vo/generated_vo_hero_atlas.vsndevts_c",
            "models/props/crate/crate.vmdl_c",
        ];
        assert_eq!(detect_heroes(paths.iter().copied(), &known), vec!["astro", "atlas"]);
        assert!(detect_heroes(["a/b.txt"].into_iter(), &known).is_empty());
    }

    #[test]
    fn only_heroes_scopes_the_index() {
        let idx = VoiceIndex::from_lines(vec![
            line("a_self_death_01", "a", Some(1.0), &[]),
            line("b_self_death_01", "b", Some(1.0), &[]),
            line("c_self_death_01", "c", Some(1.0), &[]),
        ]);
        assert_eq!(idx.heroes(), vec!["a", "b", "c"]);
        let s = idx.only_heroes(&["b".to_string()]);
        assert_eq!(s.len(), 1);
        assert_eq!(s.facets().heroes.len(), 1);
        assert_eq!(idx.only_heroes(&[]).len(), 0);
    }

    #[test]
    fn a_mod_with_lines_no_hero_says_shows_them() {
        let mut vote = line("ui_vote_01", "a", Some(1.0), &["sounds/ui/vote_01.vsnd_c"]);
        vote.hero = None;
        let idx = VoiceIndex::from_lines(vec![
            vote,
            line("npc_shop_hello_01", "npc_shop", Some(1.0), &["sounds/vo/shop_01.vsnd_c"]),
            line("a_kill_01", "a", Some(1.0), &["sounds/vo/a_01.vsnd_c"]),
        ]);
        let of = |own: &str| idx.other_speakers(&["a".to_string()], |c| c == own);
        assert_eq!(of("sounds/ui/vote_01.vsnd_c"), [NO_HERO]);
        assert_eq!(of("sounds/vo/shop_01.vsnd_c"), ["npc_shop"]);
        assert!(of("sounds/vo/a_01.vsnd_c").is_empty());
        assert_eq!(idx.only_heroes(&of("sounds/ui/vote_01.vsnd_c")).lines()[0].event, "ui_vote_01");
    }

    #[test]
    fn facets_count() {
        let idx = VoiceIndex::from_lines(vec![
            line("a_self_death_01", "a", Some(1.0), &[]),
            line("a_self_death_02", "a", Some(4.0), &[]),
            line("b_self_ultimate_cast_01", "b", None, &[]),
        ]);
        let f = idx.facets();
        assert_eq!(f.total, 3);
        assert_eq!(f.heroes, vec![Facet { id: "a".into(), count: 2 }, Facet { id: "b".into(), count: 1 }]);
        assert_eq!(f.max_duration, 4.0);
        assert!(f.categories.iter().any(|c| c.id == "death" && c.count == 2));
    }

    #[test]
    fn soundevents_become_lines() {
        let bytes = soundevents(vec![
            ("base".into(), event(None, &[])),
            ("gigawatt_kill_anyhero_01".into(), event(Some("hero_gigawatt"), &["sounds/vo/gigawatt/kill_01.vsnd", "sounds/vo/gigawatt/kill_01b.vsnd"])),
            ("gigawatt_select_01".into(), event(None, &["sounds/vo/gigawatt/select_01.vsnd_c"])),
        ]);
        let lines = lines_from_soundevents(&bytes, "soundevents/vo/generated_vo_hero_gigawatt.vsndevts_c");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].event, "gigawatt_kill_anyhero_01");
        assert_eq!(lines[0].hero.as_deref(), Some("gigawatt"));
        assert_eq!(lines[0].clips, ["sounds/vo/gigawatt/kill_01.vsnd_c", "sounds/vo/gigawatt/kill_01b.vsnd_c"]);
        assert_eq!(lines[0].duration, Some(1.5));
        assert_eq!(lines[1].hero.as_deref(), Some("gigawatt"));
        assert_eq!(lines[1].clips, ["sounds/vo/gigawatt/select_01.vsnd_c"]);
    }

    #[test]
    fn a_soundevents_file_with_an_empty_typed_list_still_gives_its_lines() {
        let events = || vec![("gigawatt_select_01".to_string(), event(None, &["sounds/vo/gigawatt/select_01.vsnd_c"]))];
        // The count is the only byte that differs between one item and two: zero it.
        let (one, two) = (data_block(events(), Some(1)), data_block(events(), Some(2)));
        let at = (0..one.len()).find(|&i| one[i] != two[i]).unwrap();
        let mut empty = one;
        empty[at] = 0;
        assert!(s2_kv3::decode(&empty).is_err());
        let lines = lines_from_soundevents(&compiled(empty), "soundevents/vo/generated_vo_hero_gigawatt.vsndevts_c");
        let select = lines.iter().find(|l| l.event == "gigawatt_select_01").unwrap();
        assert_eq!(select.clips, ["sounds/vo/gigawatt/select_01.vsnd_c"]);
    }

    #[test]
    fn garbage_soundevents_give_no_lines() {
        assert!(lines_from_soundevents(&[0u8; 40], "soundevents/vo/x.vsndevts_c").is_empty());
    }

    #[test]
    #[ignore = "reads the installed game"]
    fn real_soundevents_decode() {
        let path = "soundevents/vo/generated_vo_hero_gigawatt.vsndevts_c";
        let Some(bytes) = game_file(path) else { return };
        let lines = lines_from_soundevents(&bytes, path);
        assert!(!lines.is_empty());
        assert!(lines.iter().all(|l| l.event != "base"));
        assert!(lines.iter().any(|l| !l.clips.is_empty()));
        assert!(lines.iter().flat_map(|l| &l.clips).all(|c| c.ends_with(".vsnd_c")));
    }

    #[test]
    #[ignore = "reads the installed game; run with --release"]
    fn edits_reach_every_events_file_and_leave_other_events_alone() {
        use s2_sound::{Sound, SoundEvents};
        use std::collections::BTreeSet;
        let Some(corpus) = s2_testkit::Corpus::open() else { return };
        let layers = Layers::new(s2_vpk::VpkArchive::open(corpus.install().game_vpk()).unwrap(), None);
        let t = std::time::Instant::now();
        let map = EventsMap::build(&layers);
        eprintln!("events map: {} files, {} clips, {:?}", map.files().len(), map.clips(), t.elapsed());
        let editable: BTreeSet<String> = VoiceIndex::build(&layers).unwrap().lines().iter().flat_map(|l| l.clips.iter().cloned()).collect();
        let naming = map.files_naming(&editable);
        let haze = BTreeSet::from(["sounds/vo/haze/haze_kill_anyhero_07.vsnd_c".to_string()]);
        assert!(map.files_naming(&haze).contains("soundevents/hero/haze.vsndevts_c"));
        let read = |p: &str| if layers.contains(p) { layers.read(p).map(Some).map_err(|e| e.to_string()) } else { Ok(None) };
        let length = |b: &[u8]| Sound::parse(b).unwrap().info().unwrap().duration;
        // With no edit every file comes back byte for byte.
        let none: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for f in &naming {
            assert_eq!(update_durations(&layers.read(f).unwrap(), &none, &read).unwrap(), None, "{f}");
        }
        let outside: Vec<&str> = naming.iter().copied().filter(|f| !f.starts_with("soundevents/vo/")).collect();
        eprintln!("{} files name an editable clip, {} outside soundevents/vo/", naming.len(), outside.len());
        assert!(!outside.is_empty());
        let donor = layers.read("sounds/vo/haze/haze_kill_anyhero_07.vsnd_c").unwrap();
        let (mut checked, mut changed) = (0, 0);
        for f in outside {
            let events = SoundEvents::parse(&layers.read(f).unwrap()).unwrap();
            let Some(x) = events.events().flat_map(|e| e.vsnd_files()).map(compiled_clip).find(|c| editable.contains(c)) else { continue };
            let edited = BTreeMap::from([(x.clone(), donor.clone())]);
            for g in map.files_naming(&BTreeSet::from([x.clone()])) {
                let original = layers.read(g).unwrap();
                let rebuilt = update_durations(&original, &edited, &read).unwrap().unwrap_or_else(|| original.clone());
                let (before, after) = (SoundEvents::parse(&original).unwrap(), SoundEvents::parse(&rebuilt).unwrap());
                assert_eq!(before.events().map(|e| e.name).collect::<Vec<_>>(), after.events().map(|e| e.name).collect::<Vec<_>>(), "{g}");
                for (b, a) in before.events().zip(after.events()) {
                    let clips: Vec<String> = b.vsnd_files().into_iter().map(compiled_clip).collect();
                    if !clips.contains(&x) {
                        assert_eq!(format!("{:?}", b.fields), format!("{:?}", a.fields), "{g} {}", b.name);
                        continue;
                    }
                    let longest = clips
                        .iter()
                        .filter_map(|c| if *c == x { Some(length(&donor)) } else { read(c).unwrap().map(|bytes| length(&bytes)) })
                        .fold(0.0f64, f64::max);
                    if before.auto_duration() && longest > 0.0 {
                        assert_eq!(a.vsnd_duration(), Some(f64::from(longest as f32)), "{g} {}", b.name);
                        changed += usize::from(a.vsnd_duration() != b.vsnd_duration());
                    } else {
                        assert_eq!(a.vsnd_duration(), b.vsnd_duration(), "{g} {}", b.name);
                    }
                    checked += 1;
                }
            }
        }
        eprintln!("{checked} events checked, {changed} took a new length");
        assert!(changed > 0);
    }

    #[test]
    fn groups_and_topics() {
        assert_eq!(group_of("upgrade power1", "other"), "power1");
        assert_eq!(group_of("use power4 09 ult", "ultimate"), "power4");
        assert_eq!(group_of("ping use ability2 ping", "chat"), "ping"); // pings have their own tree
        assert_eq!(group_of("use power3 02 ability", "chat"), "power3");
        assert_eq!(group_of("kill anyhero", "kill"), "kill");
        assert_eq!(group_of("ally bebop big ult", "ultimate"), "ultimate");
        assert_eq!(topic_of("use power1 09 ability"), "use power1 ability");
        assert_eq!(topic_of("select"), "select");

        let idx = VoiceIndex::from_lines(vec![
            line("a_upgrade_power2_01", "a", Some(1.0), &["s/a1.vsnd_c"]),
            line("a_use_power1_01_ability", "a", Some(1.0), &["s/a2.vsnd_c"]),
            line("a_use_power1_02_ability", "a", Some(1.0), &["s/a3.vsnd_c", "s/a2.vsnd_c"]),
            line("b_upgrade_power1_01", "b", Some(1.0), &["s/b1.vsnd_c"]),
            line("b_kill_anyhero_01", "b", Some(1.0), &["s/b2.vsnd_c"]),
        ]);
        let t = idx.tree(&VoiceFilter::default());
        let ids: Vec<&str> = t.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, vec!["power1", "power2", "kill"]);
        assert_eq!(t[0].count, 3);
        assert_eq!(t[0].subs[0].topics[0], Facet { id: "use power1 ability".into(), count: 2 });
        assert_eq!(idx.facets().groups.len(), 3);
        let f = VoiceFilter { group: Some("power1".into()), ..Default::default() };
        assert_eq!(idx.search(&f).count(), 3);
        assert_eq!(idx.clips_matching(&f), vec!["s/a2.vsnd_c", "s/a3.vsnd_c", "s/b1.vsnd_c"]);
        let f = VoiceFilter { topic: Some("upgrade power1".into()), ..Default::default() };
        assert_eq!(idx.search(&f).count(), 1);
    }

    #[test]
    fn pings_melee_and_search() {
        let heroes: Vec<String> = ["haze", "bebop"].iter().map(|s| s.to_string()).collect();
        let sub = |label: &str| sub_of(&group_of(label, "chat"), &topic_of(label), &heroes);
        assert_eq!(group_of("ping use ability1 ping", "chat"), "ping");
        assert_eq!(topic_of("ping careful haze 02 ping"), "careful haze");
        assert_eq!(sub("ping use ability1 ping"), "abilities");
        assert_eq!(sub("ping ult ready bebop ping"), "abilities");
        assert_eq!(sub("ping use silence ping"), "items");
        assert_eq!(sub("ping silence almost ready ping"), "items");
        assert_eq!(sub("ping push yellow ping"), "lanes");
        assert_eq!(sub("ping careful haze ping"), "enemies");
        assert_eq!(sub("ping haze low health ping"), "enemies");
        assert_eq!(sub("ping with bebop ping"), "allies");
        assert_eq!(sub("ping good game ping"), "chat");
        assert_eq!(sub("ping retreat ping"), "commands");
        assert_eq!(sub_of("kill", "kill anyhero", &heroes), "");
        assert_eq!(category_of("effort melee small emote melee effort"), "melee");
        assert_eq!(category_of("effort dash emote dash"), "effort");
        assert_eq!(category_of("melee kill"), "kill");

        let idx = VoiceIndex::from_lines(vec![
            line("haze_ping_careful_bebop_01_ping", "haze", Some(1.0), &["a"]),
            line("haze_ping_retreat_01_ping", "haze", Some(1.0), &["b"]),
            line("haze_effort_melee_small_01_emote_melee_effort", "haze", Some(1.0), &["c"]),
        ]);
        let t = idx.tree(&VoiceFilter::default());
        assert_eq!(t[0].id, "ping");
        assert_eq!(t[0].subs.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["enemies", "commands"]);
        assert_eq!(t[1].subs[0].id, "");
        let n = |text: &str| idx.search(&VoiceFilter { text: text.into(), ..Default::default() }).count();
        assert_eq!(n("ping -retreat"), 1);
        assert_eq!(n("-ping"), 1);
        // The name on the screen is not the one in the files, and an old code may be in use too.
        let spellings = BTreeMap::from([("abrams".to_string(), vec!["atlas".to_string(), "bebop".to_string()])]);
        let named = |text: &str| idx.search(&VoiceFilter { text: text.into(), spellings: spellings.clone(), ..Default::default() }).count();
        assert_eq!((named("Abrams careful"), named("abrams retreat"), named("ping -abrams"), n("abrams")), (1, 0, 1, 0));
        // a scoped copy keeps the subtree found with every hero known
        assert_eq!(idx.only_heroes(&["haze".into()]).lines()[0].sub, "enemies");

        let mut f = VoiceFilter { edited: Some("muted".into()), ..Default::default() };
        f.edited_clips = std::sync::Arc::new(["a", "b"].iter().map(|s| s.to_string()).collect());
        f.muted_clips = std::sync::Arc::new(["b"].iter().map(|s| s.to_string()).collect());
        assert_eq!(idx.search(&f).count(), 1);
        f.edited = Some("replaced".into());
        assert_eq!(idx.search(&f).next().unwrap().clips, vec!["a"]);
        f.edited = Some("any".into());
        assert_eq!(idx.search(&f).count(), 2);
    }

    #[test]
    fn spreading_files_is_even_and_avoids_repeats() {
        let lines: Vec<Vec<String>> = (0..30).map(|i| (0..3).map(|t| format!("l{i}_t{t}")).collect()).collect();
        for seed in [1u64, 42, 999] {
            let out = spread_files(&lines, 4, seed);
            assert_eq!(out.len(), 90);
            let mut uses = [0usize; 4];
            out.iter().for_each(|(_, f)| uses[*f] += 1);
            assert!(uses.iter().all(|&u| u == 22 || u == 23), "{uses:?}");
            // takes of one line never share a file when there are enough files
            for l in &lines {
                let fs: Vec<usize> = out.iter().filter(|(c, _)| l.contains(c)).map(|(_, f)| *f).collect();
                let mut d = fs.clone();
                d.sort();
                d.dedup();
                assert_eq!(d.len(), fs.len(), "{fs:?}");
            }
            // the same file is not dealt twice in a row
            assert!(out.windows(2).all(|w| w[0].1 != w[1].1));
        }
        // shared clips get one file; one file, or none
        let shared = vec![vec!["x".to_string(), "y".to_string()], vec!["x".to_string()]];
        assert_eq!(spread_files(&shared, 2, 7).len(), 2);
        assert!(spread_files(&shared, 0, 7).is_empty());
        assert!(spread_files(&shared, 1, 7).iter().all(|(_, f)| *f == 0));
        // different seeds give different orders
        assert_ne!(spread_files(&lines, 4, 1), spread_files(&lines, 4, 2));
    }

    #[test]
    fn garbage_is_not_a_panic() {
        assert!(lines_from_soundevents(&[0u8; 50], "x.vsndevts_c").is_empty());
        assert!(clip_mp3(&[1, 2, 3]).is_err());
    }
}
