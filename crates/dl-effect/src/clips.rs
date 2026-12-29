//! The sequences stored in a model, played on its bones.

use std::collections::{BTreeMap, HashMap};

use s2_anim::{ChannelKind, EmbeddedAnimations};
use s2_kv3::Value;
use s2_model::{Attachment, Model};
use s2_particle_sim::{Configuration, Transform};
use s2_resource::FourCC;

use crate::body::{attached, IDLES};
use crate::figure;
use crate::motion::list;

/// What a sequence shows.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Shows {
    /// No clip: the model as it was built.
    Rest,
    /// The number of a stored clip.
    Clip(usize),
    /// Several clips at once, one of another file, or one to be put on others.
    Unknown,
}

#[derive(Debug)]
struct Sequence {
    name: String,
    activities: Vec<String>,
    looping: bool,
    shows: Shows,
    /// Whether its clip also moves what is no bone.
    beyond: bool,
}

struct Bone {
    parent: Option<usize>,
    /// From its parent.
    rest: Transform,
    /// Its number among the bones of the clips.
    stored: Option<usize>,
    bind: Transform,
}

pub(crate) struct Clips {
    stored: Option<EmbeddedAnimations>,
    sequences: Vec<Sequence>,
    bones: Vec<Bone>,
    /// Those that hold a vertex, as the model's packet numbers them.
    holding: Vec<u16>,
    /// The bones, each after its parent.
    order: Vec<usize>,
    names: HashMap<String, usize>,
    /// By name in small letters.
    attachments: BTreeMap<String, Attachment>,
}

/// Which sequence plays and how much of it has played, 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Moment {
    pub sequence: usize,
    pub part: f32,
}

/// What the author's tool shows when nothing was picked, menus, and how a hero stands anyway.
fn says_nothing(sequence: &str) -> bool {
    ["", "ref", "bindpose"].contains(&sequence) || sequence.starts_with("ui_") || IDLES.contains(&sequence)
}

impl Clips {
    pub fn read(vmdl: &[u8]) -> Result<Clips, String> {
        let model = Model::parse(vmdl).map_err(|e| e.to_string())?;
        let stored = EmbeddedAnimations::parse(vmdl).map_err(|e| e.to_string())?;
        let block = model.resource().find(FourCC(*b"ASEQ")).map(|(_, b)| s2_kv3::decode(b)).transpose().map_err(|e| e.to_string())?;
        let sequences = block.map_or_else(Vec::new, |b| sequences(&b.to_value(), stored.as_ref()));
        let (skeleton, bind) = (model.skeleton().map_err(|e| e.to_string())?, model.bind_pose().map_err(|e| e.to_string())?);
        let keys = stored.as_ref().map_or(&[][..], |s| s.bones());
        let places: HashMap<String, usize> = keys.iter().enumerate().rev().map(|(i, b)| (b.name.to_ascii_lowercase(), i)).collect();
        let bones = skeleton.iter().zip(bind).map(|(b, p)| Bone {
            parent: usize::try_from(b.parent).ok(),
            rest: Transform { position: b.position, rotation: b.rotation, scale: b.scale },
            stored: places.get(&b.name.to_ascii_lowercase()).copied(),
            bind: Transform { position: p.position, rotation: p.rotation, scale: p.scale },
        });
        let bones: Vec<Bone> = bones.collect();
        let depth = |mut i: usize| {
            let mut n = 0;
            while let Some(p) = bones[i].parent.filter(|_| n < bones.len()) {
                (i, n) = (p, n + 1);
            }
            n
        };
        let mut order: Vec<usize> = (0..bones.len()).collect();
        order.sort_by_cached_key(|i| depth(*i));
        let names = skeleton.iter().enumerate().rev().map(|(i, b)| (b.name.to_ascii_lowercase(), i)).collect();
        let attachments = model.attachments().map_err(|e| e.to_string())?.into_iter().map(|a| (a.key.to_ascii_lowercase(), a)).collect();
        let holding = figure::bones(&model).map_err(|e| e.to_string())?;
        Ok(Clips { stored, sequences, bones, holding, order, names, attachments })
    }

    /// How many bones [`Self::moves`] gives.
    pub fn count(&self) -> usize {
        self.holding.len()
    }

    /// The number of the sequence with this name, or without one of the first that stands for the activity.
    pub fn named(&self, name: &str, activity: &str) -> Option<usize> {
        if !name.is_empty() {
            return self.sequences.iter().position(|s| s.name.eq_ignore_ascii_case(name));
        }
        self.sequences.iter().position(|s| s.activities.iter().any(|a| a.eq_ignore_ascii_case(activity)))
    }

    /// The sequence in which the author of an effect looked at it on `model`, with its name in small letters: of the
    /// configuration `used`, else of the one for looking, else of another.
    pub fn shown(&self, of: &[Configuration], model: &str, used: &str) -> Option<(usize, String)> {
        let mut all: Vec<&Configuration> = of.iter().filter(|c| c.model.eq_ignore_ascii_case(model)).collect();
        all.sort_by_key(|c| (!c.name.eq_ignore_ascii_case(used), !c.name.eq_ignore_ascii_case("preview")));
        all.into_iter().find_map(|c| {
            let name = c.sequence.to_ascii_lowercase();
            let sequence = self.named(&name, "").filter(|s| !says_nothing(&name) && self.moves_bones(Some(*s)))?;
            Some((sequence, name))
        })
    }

    /// A number it does not have plays the first; `None` without any sequence.
    fn known(&self, sequence: Option<usize>) -> Option<usize> {
        sequence.filter(|s| *s < self.sequences.len()).or((!self.sequences.is_empty()).then_some(0))
    }

    /// Whether [`Self::places`] plays a sequence, or without a number each of them, and whether that is all of it.
    pub fn plays(&self, sequence: Option<usize>) -> (bool, bool) {
        let of = |s: &Sequence| (s.shows != Shows::Unknown, !s.beyond);
        match sequence {
            Some(_) => self.known(sequence).and_then(|s| self.sequences.get(s)).map_or((false, true), of),
            None => self.sequences.iter().map(of).fold((true, true), |a, b| (a.0 && b.0, a.1 && b.1)),
        }
    }

    /// Whether a sequence, or without a number any of them, moves a bone.
    pub fn moves_bones(&self, sequence: Option<usize>) -> bool {
        let clip = |s: &Sequence| matches!(s.shows, Shows::Clip(_));
        match sequence {
            Some(_) => self.known(sequence).and_then(|s| self.sequences.get(s)).is_some_and(clip),
            None => self.sequences.iter().any(clip),
        }
    }

    /// Where a sequence is after `time`, at so many frames a second.
    pub fn moment(&self, sequence: Option<usize>, looping: bool, time: f32, rate: f32) -> Option<Moment> {
        let sequence = self.known(sequence)?;
        let s = &self.sequences[sequence];
        let frames = match s.shows {
            Shows::Clip(c) => self.stored.as_ref()?.animations().get(c)?.frame_count.max(1) as f32,
            _ => 1.0,
        };
        let part = time * rate / frames;
        let part = if looping || s.looping { part - part.floor() } else { part.clamp(0.0, 1.0) };
        Some(Moment { sequence, part: if part.is_finite() { part } else { 0.0 } })
    }

    /// Where a sequence is after `seconds` at the speed of its clip, over and over.
    pub fn round(&self, sequence: usize, seconds: f32) -> Option<Moment> {
        let Shows::Clip(clip) = self.sequences.get(sequence)?.shows else { return None };
        self.moment(Some(sequence), true, seconds, self.stored.as_ref()?.animations().get(clip)?.fps)
    }

    /// How many frames the clip of a sequence has, and the seconds of one round.
    pub fn length(&self, sequence: usize) -> Option<(u32, f32)> {
        let Shows::Clip(clip) = self.sequences.get(sequence)?.shows else { return None };
        let clip = self.stored.as_ref()?.animations().get(clip)?;
        let seconds = clip.frame_count.max(1) as f32 / clip.fps;
        (seconds.is_finite() && seconds > 0.0).then_some((clip.frame_count, seconds))
    }

    /// Every bone from its parent; `None` for what cannot be played.
    pub fn turns(&self, at: Moment) -> Option<Vec<Transform>> {
        let Shows::Clip(clip) = self.sequences.get(at.sequence)?.shows else { return None };
        let stored = self.stored.as_ref()?;
        let last = stored.animations().get(clip)?.frame_count.checked_sub(1)?;
        let frame = at.part * last as f32;
        let (first, between) = ((frame as u32).min(last), frame.fract());
        let mut pose = stored.pose(clip, first).ok()?;
        if between > 0.0 && first < last {
            pose = pose.iter().zip(stored.pose(clip, first + 1).ok()?).map(|(a, b)| s2_anim::blend(a, &b, between)).collect();
        }
        let own = |b: &Bone| b.stored.and_then(|k| pose.get(k)).map_or(b.rest, |t| Transform { position: t.translation, rotation: t.rotation, scale: t.scale });
        Some(self.bones.iter().map(own).collect())
    }

    /// Every bone in the space of the model; `None` for what cannot be played.
    pub fn places(&self, at: Moment) -> Option<Vec<Transform>> {
        let turns = self.turns(at)?;
        Some(self.joined(&turns))
    }

    /// Bones given from their parents, in the space of the model.
    pub fn joined(&self, turns: &[Transform]) -> Vec<Transform> {
        let mut out = vec![Transform::IDENTITY; self.bones.len()];
        for (i, own) in self.order.iter().filter_map(|i| Some((*i, *turns.get(*i)?))) {
            out[i] = self.bones[i].parent.and_then(|p| out.get(p)).map_or(own, |p| p.then(own));
        }
        out
    }

    /// What moves the meshes from where they were built to where the bones are: for each bone that holds a vertex a
    /// turn (x, y, z, w), a place and a size.
    pub fn moves(&self, places: &[Transform]) -> Vec<[f32; 8]> {
        let numbers = |bone: &u16| {
            let i = usize::from(*bone);
            let moved = self.bones.get(i).zip(places.get(i)).map_or(Transform::IDENTITY, |(b, at)| at.then(back(&b.bind)));
            let ([a, b, c, d], [x, y, z]) = (moved.rotation, moved.position);
            [a, b, c, d, x, y, z, moved.scale]
        };
        self.holding.iter().map(numbers).collect()
    }

    /// An attachment, by its name in small letters, when the bones are there.
    pub fn attachment(&self, name: &str, places: &[Transform]) -> Option<Transform> {
        attached(self.attachments.get(name)?, |bone| places.get(*self.names.get(&bone.to_ascii_lowercase())?).copied())
    }
}

fn back(t: &Transform) -> Transform {
    let [x, y, z, w] = t.rotation;
    let turn = Transform { position: [0.0; 3], rotation: [-x, -y, -z, w], scale: if t.scale == 0.0 { 1.0 } else { 1.0 / t.scale } };
    turn.then(Transform { position: t.position.map(|v| -v), ..Transform::IDENTITY })
}

fn sequences(all: &Value, stored: Option<&EmbeddedAnimations>) -> Vec<Sequence> {
    let names: Vec<&str> = list(all, "m_localSequenceNameArray").iter().map(|n| n.as_str().unwrap_or_default()).collect();
    let known: BTreeMap<&str, &Value> = list(all, "m_localS1SeqDescArray").iter().filter_map(|s| Some((s.get("m_sName")?.as_str()?, s))).collect();
    let read = |name: &&str| {
        let s = known.get(name).copied();
        let from = s.and_then(|s| s.get("m_fetch")).map_or(&[][..], |f| list(f, "m_localReferenceArray"));
        let clip = |r: &Value| {
            let stored = stored?;
            let clip = stored.find(names.get(usize::try_from(r.as_i64()?).ok()?)?)?;
            (!stored.animations()[clip].delta && !stored.holds_offsets(clip)).then_some(clip)
        };
        let alone = s.is_some_and(|s| list(s, "m_autoLayerArray").is_empty());
        let shows = match from {
            [] if alone => Shows::Rest,
            [one] if alone => clip(one).map_or(Shows::Unknown, Shows::Clip),
            _ => Shows::Unknown,
        };
        let beyond = matches!(shows, Shows::Clip(c) if stored.is_some_and(|a| moves_more(a, c)));
        let activities = s.map_or(&[][..], |s| list(s, "m_activityArray")).iter().filter_map(|a| Some(a.get("m_name")?.as_str()?.to_owned())).collect();
        let looping = s.and_then(|s| s.get("m_flags")?.get("m_bLooping")?.as_bool()).unwrap_or(false);
        Sequence { name: (*name).to_owned(), activities, looping, shows, beyond }
    };
    names.iter().map(read).collect()
}

/// Whether a clip has values for shapes, materials and the like.
fn moves_more(all: &EmbeddedAnimations, clip: usize) -> bool {
    let of = |s: &usize| all.segments().get(*s).and_then(|s| all.channels().get(s.channel)).is_some_and(|c| c.kind == ChannelKind::Other);
    all.animations()[clip].blocks.iter().flat_map(|b| &b.segments).any(of)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{arr, effect, int, obj, s};

    fn clips(sequences: Vec<Sequence>) -> Clips {
        let turned = Transform { position: [10.0, 0.0, 5.0], rotation: [0.0, 0.0, 0.5_f32.sqrt(), 0.5_f32.sqrt()], scale: 2.0 };
        let bones = vec![Bone { parent: None, rest: turned, stored: None, bind: turned }];
        Clips { stored: None, sequences, bones, holding: vec![0], order: vec![0], names: HashMap::from([("hand".into(), 0)]), attachments: BTreeMap::new() }
    }

    fn sequence(name: &str, looping: bool, shows: Shows) -> Sequence {
        Sequence { name: name.into(), activities: vec![format!("ACT_{name}")], looping, shows, beyond: false }
    }

    #[test]
    fn a_sequence_goes_on_or_stays_at_its_end() {
        let c = clips(vec![sequence("once", false, Shows::Rest), sequence("round", true, Shows::Unknown)]);
        assert_eq!([c.named("ROUND", "ACT_once"), c.named("", "act_round"), c.named("gone", "ACT_once")], [Some(1), Some(1), None]);
        let part = |n, looping, time| c.moment(n, looping, time, 0.5).map(|m| (m.sequence, m.part));
        assert_eq!([part(Some(0), false, 1.0), part(Some(0), false, 5.0), part(Some(0), true, 2.5)], [Some((0, 0.5)), Some((0, 1.0)), Some((0, 0.25))]);
        assert_eq!([part(Some(1), false, 2.5), part(Some(9), false, 1.0), part(None, false, f32::NAN)], [Some((1, 0.25)), Some((0, 0.5)), Some((0, 0.0))]);
        assert_eq!([c.plays(Some(0)), c.plays(Some(1)), c.plays(None)], [(true, true), (false, true), (false, true)]);
        let c = clips(vec![sequence("still", false, Shows::Rest), sequence("run", false, Shows::Clip(0))]);
        assert_eq!([Some(0), Some(1), Some(7), None].map(|n| c.moves_bones(n)), [false, true, false, true]);
        assert_eq!(clips(Vec::new()).moment(Some(0), false, 1.0, 1.0), None);
    }

    #[test]
    fn bones_move_the_meshes_from_where_they_were_built() {
        let c = clips(Vec::new());
        let at = |place: Transform, v: [f32; 3]| {
            let [a, b, c, d, x, y, z, scale] = c.moves(&[place])[0];
            Transform { position: [x, y, z], rotation: [a, b, c, d], scale }.place(v)
        };
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-4);
        let bind = c.bones[0].bind;
        assert!(near(at(bind, [3.0, 4.0, 5.0]), [3.0, 4.0, 5.0]));
        assert!(near(at(Transform { position: [11.0, 0.0, 5.0], ..bind }, [3.0, 4.0, 5.0]), [4.0, 4.0, 5.0]));
        let few = Clips { holding: Vec::new(), ..clips(Vec::new()) };
        assert!(few.moves(&[bind]).is_empty() && few.count() == 0, "a bone that holds nothing is not sent");
        assert!(near(at(Transform { scale: 4.0, ..bind }, [10.0, 1.0, 5.0]), [10.0, 2.0, 5.0]));
    }

    #[test]
    fn the_author_of_an_effect_says_the_pose() {
        let names = ["ref", "primary_stand_idle", "ability_leap", "primary_run_n"];
        let c = clips(names.map(|n| sequence(n, false, Shows::Clip(0))).into_iter().chain([sequence("still", false, Shows::Rest)]).collect());
        let shown = |all: &[(&str, &str, &str)], used| {
            let one = |&(name, model, q): &(&str, &str, &str)| {
                obj(vec![("m_name", s(name)), ("m_previewState", obj(vec![("m_previewModel", s(model)), ("m_sequenceName", s(q))]))])
            };
            let file = s2_particle::ParticleFile::read(&effect(vec![("m_controlPointConfigurations", arr(all.iter().map(one).collect()))])).unwrap();
            c.shown(crate::sim::Program::build(&file).unwrap().configurations(), "a.vmdl", used).map(|(_, n)| n)
        };
        assert_eq!(shown(&[("preview", "A.vmdl", "Ability_Leap")], "game").as_deref(), Some("ability_leap"));
        assert_eq!(shown(&[("preview", "a.vmdl", "ability_leap"), ("game", "a.vmdl", "primary_run_n")], "game").as_deref(), Some("primary_run_n"));
        assert_eq!(
            shown(&[("game", "a.vmdl", "ref"), ("other", "a.vmdl", "primary_run_n"), ("preview", "a.vmdl", "ability_leap")], "game").as_deref(),
            Some("ability_leap")
        );
        for no in ["ref", "primary_stand_idle", "still", "gone", ""] {
            assert_eq!(shown(&[("preview", "a.vmdl", no)], "game"), None, "{no}");
        }
        assert_eq!(shown(&[("preview", "b.vmdl", "ability_leap")], "game"), None, "of another model");
    }

    #[test]
    fn a_sequence_of_several_clips_or_of_a_missing_one_is_not_played() {
        let of = |name: &'static str, from: Vec<i64>| {
            obj(vec![("m_sName", s(name)), ("m_fetch", obj(vec![("m_localReferenceArray", arr(from.into_iter().map(int).collect()))]))])
        };
        let names = arr(["still", "far", "both"].map(s).to_vec());
        let all = obj(vec![
            ("m_localSequenceNameArray", names),
            ("m_localS1SeqDescArray", arr(vec![of("still", vec![]), of("far", vec![1]), of("both", vec![0, 1])])),
        ]);
        assert_eq!(sequences(&all.to_value(), None).iter().map(|s| s.shows).collect::<Vec<_>>(), [Shows::Rest, Shows::Unknown, Shows::Unknown]);
    }
}
