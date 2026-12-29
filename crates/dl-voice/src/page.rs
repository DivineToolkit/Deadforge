//! What the Voicelines page shows: whose lines, and one page of them.

use std::collections::HashSet;
use std::sync::Arc;

use s2_vpk::{Layers, VpkArchive};
use serde::{Deserialize, Serialize};

use crate::{detect_heroes, Facet, Facets, VoiceFilter, VoiceIndex, VoiceLine};

/// Most lines of one page.
const MOST_ROWS: usize = 1000;

#[derive(Debug, Serialize)]
pub struct VoiceInfo {
    /// Filter choices for the lines currently in scope.
    pub facets: Facets,
    /// Every playable hero that has voice events, to pick more from.
    pub all_heroes: Vec<Facet>,
    /// The other speakers: shopkeeper, announcers, lines without a hero.
    pub others: Vec<Facet>,
    /// Heroes in scope; `None` = all (the opened VPK is the game itself).
    pub scope: Option<Vec<String>>,
    /// Heroes found from the opened VPK's own files.
    pub detected: Vec<String>,
}

impl VoiceInfo {
    /// `shown` holds the lines of `full` in scope; `chosen` are the heroes the user picked, if any were.
    pub fn new(full: &VoiceIndex, shown: &VoiceIndex, chosen: Option<Vec<String>>, playable: &[String], layers: &Layers) -> VoiceInfo {
        let detected = if layers.has_base() { full.speakers_of(layers.top(), playable) } else { Vec::new() };
        let scope = layers.has_base().then(|| chosen.unwrap_or_else(|| detected.clone()));
        let (all_heroes, others) = full.facets().heroes.into_iter().partition(|h| playable.contains(&h.id));
        VoiceInfo { facets: shown.facets(), all_heroes, others, scope, detected }
    }
}

#[derive(Debug, PartialEq, Serialize)]
pub struct VoicePage {
    pub matches: usize,
    pub rows: Vec<VoiceLine>,
    /// For a page of no rows, see [`VoiceIndex::touched`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub touched: Option<Touched>,
}

/// What a change of every line that passes a filter, or of one line, touches.
#[derive(Debug, PartialEq, Serialize)]
pub struct Touched {
    /// Those with a clip.
    pub lines: usize,
    /// Each once, also when lines share it.
    pub clips: usize,
    pub speakers: Vec<String>,
    /// Other lines, which change too as they share a clip.
    pub also: Vec<AlsoTouched>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct AlsoTouched {
    pub speaker: String,
    pub label: String,
}

/// All clips of one line, or some of them.
#[derive(Debug, Deserialize)]
pub struct LineTakes {
    pub event: String,
    pub source: String,
    pub clips: Vec<String>,
}

fn touch(lines: &[&VoiceLine], clips: &HashSet<&str>, all: &VoiceIndex) -> Touched {
    let speakers: std::collections::BTreeSet<&str> = lines.iter().map(|l| l.speaker()).collect();
    let counted: HashSet<(&str, &str)> = lines.iter().map(|l| (l.source.as_str(), l.event.as_str())).collect();
    let also = all.lines().iter().filter(|l| l.clips.iter().any(|c| clips.contains(c.as_str())) && !counted.contains(&(l.source.as_str(), l.event.as_str())));
    Touched {
        lines: lines.len(),
        clips: clips.len(),
        speakers: speakers.into_iter().map(str::to_owned).collect(),
        also: also.map(|l| AlsoTouched { speaker: l.speaker().to_owned(), label: l.label.clone() }).collect(),
    }
}

impl VoiceIndex {
    /// Whose lines a mod has: heroes named in its paths, and other speakers it has clips of.
    pub fn speakers_of(&self, of: &VpkArchive, playable: &[String]) -> Vec<String> {
        let mut found = detect_heroes(of.entries().iter().map(|e| e.path()), &self.heroes());
        let more = self.other_speakers(playable, |c| of.get(c).is_some());
        found.extend(more.into_iter().filter(|s| !found.contains(s)).collect::<Vec<_>>());
        found
    }

    /// The lines shown before anyone chooses: those of the mod's speakers, or all when the game itself is opened.
    pub fn shown_for(self: &Arc<Self>, layers: &Layers, playable: &[String]) -> Arc<VoiceIndex> {
        if layers.has_base() {
            Arc::new(self.only_heroes(&self.speakers_of(layers.top(), playable)))
        } else {
            self.clone()
        }
    }

    /// What a change of the lines here that pass `f` touches; `all` holds every line of the game and the mod.
    pub fn touched(&self, f: &VoiceFilter, all: &VoiceIndex) -> Touched {
        let lines: Vec<&VoiceLine> = self.search(f).filter(|l| !l.clips.is_empty()).collect();
        let clips = lines.iter().flat_map(|l| &l.clips).map(String::as_str).collect();
        touch(&lines, &clips, all)
    }

    /// What a change of `takes` touches; this index holds every line of the game and the mod.
    pub fn touched_by(&self, takes: &LineTakes) -> Touched {
        let line: Vec<&VoiceLine> = self.lines().iter().filter(|l| l.event == takes.event && l.source == takes.source).collect();
        touch(&line, &takes.clips.iter().map(String::as_str).collect(), self)
    }

    /// The lines that pass `f`, from number `offset` on, and how many there are in all.
    pub fn page(&self, f: &VoiceFilter, offset: usize, limit: usize) -> VoicePage {
        let mut page = VoicePage { matches: 0, rows: Vec::new(), touched: None };
        for l in self.search(f) {
            if page.matches >= offset && page.rows.len() < limit.min(MOST_ROWS) {
                page.rows.push(l.clone());
            }
            page.matches += 1;
        }
        page
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines_from_soundevents;
    use crate::testdata::events;
    use s2_kv3::Value;

    fn index(lines: usize) -> VoiceIndex {
        let names: Vec<String> = (0..lines).map(|i| format!("a_line_{i:04}")).collect();
        let file = events(names.iter().map(|n| (n.as_str(), Value::Object(vec![]))).collect());
        VoiceIndex::from_lines(lines_from_soundevents(&file, "soundevents/vo/x.vsndevts_c"))
    }

    #[test]
    fn a_page_counts_every_line_and_holds_a_thousand_at_most() {
        let all = index(1005);
        let page = |offset, limit| all.page(&VoiceFilter::default(), offset, limit);
        assert_eq!((page(0, 5000).matches, page(0, 5000).rows.len()), (1005, 1000));
        assert_eq!(page(1000, 200).rows, all.lines()[1000..]);
        assert_eq!((page(0, 0).matches, page(2000, 10).rows.len()), (1005, 0));
    }
}
