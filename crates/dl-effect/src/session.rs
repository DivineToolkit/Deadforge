//! A running effect on its own thread, alone or with the systems it starts. The page asks for frames by number; the
//! thread steps to them, or goes back to a saved state first.

use std::collections::BTreeMap;
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use s2_particle::List;
use serde::{Deserialize, Serialize};

use crate::body::Body;
use crate::figure;
use crate::info::Probe;
use crate::near::Seen;
use crate::open::{Picture, Statue};
use crate::packet::{Frames, Head};
use crate::scene::{Camera, Scene};
use crate::sim::{self, Cast, Drawn, Ending, Play, Props, Source, Start, Tables};
use crate::{texture, Files};

/// A reply stops growing here; one frame always fits.
const MAX_REPLY: usize = 256 * 1024;
const MAX_FRAMES: u32 = 64;
const MAX_SAVED_BYTES: usize = 64 * 1024 * 1024;
/// Steps a jump may need from the nearest saved state.
const MAX_JUMP: u32 = 40_000;
/// What it may cost to catch up with the moment shown after a change: steps, and time.
const CATCH_UP: (u32, Duration) = (4_000, Duration::from_millis(150));
/// The same for playing a moment again after the camera has moved. Tests may be slow.
const LOOK_BACK: (u32, Duration) = (2 * CATCH_UP.0, Duration::from_millis(if cfg!(test) { 3_600_000 } else { 500 }));
const FIRST_RATE: f32 = 60.0;
const FIRST_CAST: Cast = Cast::Game(1);

const GONE: &str = "The simulation of this effect stopped because of a fault. Open the effect again.";

/// What the page can change while an effect plays; the effect is simulated from its start again.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Change {
    /// Frames simulated a second.
    pub rate: Option<f32>,
    pub cast: Option<Cast>,
    /// Every control point placed by hand; the others are where they begin.
    pub points: Option<Vec<Placed>>,
    /// Every part that is turned off.
    pub off: Option<Vec<Off>>,
    /// Seconds into the effect to go on from, when that costs little.
    pub shown: Option<f64>,
}

/// How an effect goes on after a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Changed {
    /// The number its frames carry from now on.
    pub generation: u32,
    /// The frame it goes on from.
    pub tick: u32,
    /// False when the moment asked for costs too much, so that it plays from its start.
    pub caught_up: bool,
}

/// A control point placed by hand.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Placed {
    pub point: usize,
    pub at: [f32; 3],
}

/// A part to play without: the system, the member of the file with its list, and its position there.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Off {
    pub system: usize,
    pub list: String,
    pub index: usize,
}

/// One system that runs, and what the page draws it with.
pub(crate) struct System {
    pub props: Props,
    /// What the numbers of its renderers begin with.
    pub first: usize,
    /// Else it only runs, for what it does to others.
    pub seen: bool,
}

/// The hero, and the control points it stands at.
#[derive(Clone, Default)]
pub(crate) struct Stand {
    pub points: Vec<usize>,
    pub hero: Option<Body>,
}

/// How a running effect is told to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stop {
    /// The frame at which it is told.
    pub at: u32,
    pub how: Ending,
}

enum Ask {
    Frames { from: u32, count: u32, reply: SyncSender<Result<Vec<u8>, String>> },
    Change { change: Change, reply: SyncSender<Result<Changed, String>> },
    Stop { stop: Option<Stop>, reply: SyncSender<Result<u32, String>> },
}

/// Dropping it ends the thread.
pub struct Session {
    asks: SyncSender<Ask>,
    scene: Arc<Scene>,
    files: Arc<dyn Files>,
    pictures: Vec<Picture>,
    statues: Vec<Statue>,
    hero: Option<Body>,
}

impl Session {
    pub(crate) fn start(
        source: Source,
        systems: Vec<System>,
        tables: Tables,
        starts: Vec<Start>,
        stand: Stand,
        files: Arc<dyn Files>,
        (pictures, statues): (Vec<Picture>, Vec<Statue>),
    ) -> Result<(Session, Probe), String> {
        let (asks, waiting) = sync_channel(8);
        let (ready, probed) = sync_channel(1);
        let scene = Scene::new(Arc::clone(&files));
        let seen = Arc::clone(&scene);
        let hero = stand.hero.clone();
        let run = move || match Runner::new(source, systems, tables, starts, stand, scene) {
            Ok(mut r) => {
                if ready.send(Ok(r.probe())).is_ok() {
                    r.answer(&waiting);
                }
            }
            Err(e) => drop(ready.send(Err(e))),
        };
        std::thread::Builder::new().name("effect".into()).spawn(run).map_err(|e| format!("The simulation could not start: {e}"))?;
        let probe = probed.recv().map_err(|_| GONE.to_string())??;
        Ok((Session { asks, scene: seen, files, pictures, statues, hero }, probe))
    }

    /// Where it is looked at from, for the frames asked for from now on.
    pub fn look(&self, from: Camera) {
        self.scene.look(from);
    }

    /// Up to `count` frames from `from` on, fewer when they are large: see [`crate::packet`]. None when the camera has moved and
    /// playing up to `from` again costs too much: asked once more, they go by what was played before.
    pub fn frames(&self, from: u32, count: u32) -> Result<Vec<u8>, String> {
        self.ask(|reply| Ask::Frames { from, count, reply })
    }

    /// Plays the effect with other settings from now on.
    pub fn change(&self, change: Change) -> Result<Changed, String> {
        self.ask(|reply| Ask::Change { change, reply })
    }

    /// Tells the effect to end, or not at all. Returns the number its frames carry from now on.
    pub fn stop(&self, stop: Option<Stop>) -> Result<u32, String> {
        self.ask(|reply| Ask::Stop { stop, reply })
    }

    /// A texture of [`crate::EffectInfo::textures`], no side longer than `most`.
    pub fn texture(&self, index: usize, most: u32) -> Result<Vec<u8>, String> {
        match self.pictures.get(index).ok_or("The effect has no such texture.")? {
            Picture::File(name) => texture::packet(&self.files.read(name)?, most).map_err(|e| format!("{name}: {e}")),
            Picture::Gradient(row) => Ok(texture::row_packet(&row[..])),
        }
    }

    /// A model of [`crate::EffectInfo::models`].
    pub fn model(&self, index: usize) -> Result<Vec<u8>, String> {
        match self.statues.get(index).ok_or("The effect has no such model.")? {
            Statue::File(name) => figure::packet(&self.files.read(name)?).map_err(|e| format!("{name}: {e}")),
            Statue::Hero(file) => figure::packet(file),
        }
    }

    /// How the hero stands, over and over: see [`crate::packet`]. Empty when nobody is there or moves.
    pub fn hero(&self) -> Vec<u8> {
        self.hero.as_ref().map(Body::motion).unwrap_or_default()
    }

    fn ask<T>(&self, ask: impl FnOnce(SyncSender<Result<T, String>>) -> Ask) -> Result<T, String> {
        let (reply, answer) = sync_channel(1);
        self.asks.send(ask(reply)).map_err(|_| GONE.to_string())?;
        answer.recv().map_err(|_| GONE.to_string())?
    }
}

/// States to go back to: the start, then one every so many frames, fewer as the memory fills.
struct Saved {
    states: Vec<(u32, Play)>,
    every: u32,
    most: usize,
}

impl Saved {
    fn new(start: Play, max_particles: usize) -> Saved {
        // About what one particle takes with all its attributes.
        let each = start.alive().len() * 16 * 1024 + max_particles * 1024;
        Saved { states: vec![(0, start)], every: 30, most: (MAX_SAVED_BYTES / each).clamp(2, 600) }
    }

    fn note(&mut self, tick: u32, state: &Play) {
        if !tick.is_multiple_of(self.every) || self.states.last().is_some_and(|(t, _)| *t >= tick) {
            return;
        }
        self.states.push((tick, state.clone()));
        if self.states.len() > self.most {
            self.every *= 2;
            self.states.retain(|(t, _)| t.is_multiple_of(self.every));
        }
    }

    /// The last state not after `tick`.
    fn before(&self, tick: u32) -> Option<&(u32, Play)> {
        self.states.iter().rev().find(|(t, _)| *t <= tick)
    }
}

/// The effect at its begin.
fn begin(source: &Source, (tables, scene): (&Tables, &Arc<Scene>), cast: Cast, starts: &[Start], stand: &Stand, hand: &[Placed]) -> Result<Play, String> {
    let mut play = Play::new(source, tables, cast, scene)?;
    if let Some(hero) = &stand.hero {
        stand.points.iter().for_each(|p| play.stand(*p, hero));
    }
    starts.iter().for_each(|s| play.place(s));
    for p in hand {
        let start = starts.iter().find(|s| s.point == p.point);
        play.place(&start.map_or_else(|| Start::new(p.point, p.at), |s| s.moved(p.at)));
    }
    Ok(play)
}

struct Runner {
    source: Source,
    systems: Vec<System>,
    /// The effect without the parts that are off.
    playing: Source,
    tables: Tables,
    scene: Arc<Scene>,
    starts: Vec<Start>,
    stand: Stand,
    /// Points placed by hand.
    hand: Vec<Placed>,
    rate: f32,
    cast: Cast,
    generation: u32,
    tick: u32,
    stop: Option<Stop>,
    state: Play,
    saved: Saved,
    /// What the particles do goes by the camera; the saved states were played before this one.
    steered: bool,
    from: Camera,
    /// States were kept that an earlier camera made.
    stale: bool,
    drawn: Vec<Drawn>,
}

impl Runner {
    fn new(source: Source, systems: Vec<System>, tables: Tables, starts: Vec<Start>, stand: Stand, scene: Arc<Scene>) -> Result<Runner, String> {
        let state = begin(&source, (&tables, &scene), FIRST_CAST, &starts, &stand, &[])?;
        let saved = Saved::new(state.clone(), source.max_particles());
        let drawn = systems.iter().map(|s| Drawn::new(s.props.clone())).collect();
        let playing = source.clone();
        let (steered, from) = (source.is_steered(), scene.camera());
        Ok(Runner {
            source,
            systems,
            playing,
            tables,
            scene,
            starts,
            stand,
            hand: Vec::new(),
            rate: FIRST_RATE,
            cast: FIRST_CAST,
            generation: 0,
            tick: 0,
            stop: None,
            state,
            saved,
            steered,
            from,
            stale: false,
            drawn,
        })
    }

    fn answer(&mut self, asks: &Receiver<Ask>) {
        while let Ok(ask) = asks.recv() {
            // The page may have left meanwhile.
            match ask {
                Ask::Frames { from, count, reply } => drop(reply.send(self.frames(from, count))),
                Ask::Change { change, reply } => drop(reply.send(self.change(change))),
                Ask::Stop { stop, reply } => drop(reply.send(self.stop(stop))),
            }
        }
    }

    fn change(&mut self, change: Change) -> Result<Changed, String> {
        let rate = change.rate.unwrap_or(self.rate);
        if !(10.0..=1000.0).contains(&rate) {
            return Err("The preview runs 10 to 1000 frames a second.".into());
        }
        let cast = change.cast.unwrap_or(self.cast);
        let playing = match &change.off {
            Some(off) => self.source.without(&off.iter().map(named).collect::<Result<Vec<_>, _>>()?)?,
            None => self.playing.clone(),
        };
        let hand = change.points.unwrap_or_else(|| self.hand.clone());
        let state = begin(&playing, (&self.tables, &self.scene), cast, &self.starts, &self.stand, &hand)?;
        self.saved = Saved::new(state.clone(), playing.max_particles());
        (self.steered, self.from, self.stale) = (playing.is_steered(), self.scene.camera(), false);
        // The same frame is another moment at another rate.
        self.stop = self.stop.filter(|_| rate == self.rate);
        (self.rate, self.cast, self.tick, self.state, self.playing, self.hand) = (rate, cast, 0, state, playing, hand);
        self.generation = self.generation.wrapping_add(1);
        let caught_up = change.shown.is_none_or(|s| self.catch_up((s * f64::from(rate)).round() as u32, CATCH_UP));
        Ok(Changed { generation: self.generation, tick: self.tick, caught_up })
    }

    /// Steps from the start to `tick`; stays at the start when that costs more than `most`.
    fn catch_up(&mut self, tick: u32, most: (u32, Duration)) -> bool {
        let started = Instant::now();
        while self.tick < tick {
            if tick > most.0 || started.elapsed() >= most.1 {
                (self.tick, self.state) = self.saved.states[0].clone();
                return false;
            }
            self.step();
        }
        true
    }

    fn stop(&mut self, stop: Option<Stop>) -> Result<u32, String> {
        // What was played after either moment no longer counts.
        let kept = self.stop.into_iter().chain(stop).map(|s| s.at).min().unwrap_or(0);
        self.saved.states.retain(|(t, _)| *t <= kept);
        if self.tick > kept {
            let Some((t, state)) = self.saved.before(kept).cloned() else { return Err(GONE.into()) };
            (self.tick, self.state) = (t, state);
        }
        self.stop = stop;
        self.generation = self.generation.wrapping_add(1);
        Ok(self.generation)
    }

    fn frames(&mut self, from: u32, count: u32) -> Result<Vec<u8>, String> {
        let mut out = Frames::new(self.generation);
        if !self.look(from, LOOK_BACK) {
            return Ok(out.finish(self.stale));
        }
        self.go_to(from)?;
        for i in 0..count.clamp(1, MAX_FRAMES) {
            if i > 0 {
                if out.len() >= MAX_REPLY {
                    break;
                }
                self.step();
            }
            self.draw();
            let alive = self.state.alive();
            let (drawn, systems) = (&self.drawn, &self.systems);
            let write = |o: &mut Vec<u8>| drawn.iter().zip(systems).filter(|(_, s)| s.seen).map(|(d, s)| d.write(s.first, o)).sum();
            let broken = drawn.iter().zip(systems).filter(|(_, s)| s.seen).map(|(d, _)| d.broken()).sum();
            let (ended, sort) = (self.state.is_finished(), self.state.sort());
            out.add(&Head { tick: self.tick, seconds: self.state.seconds(), alive: &alive, ended, broken, sort }, write);
        }
        Ok(out.finish(self.stale))
    }

    fn draw(&mut self) {
        self.state.draw(&mut self.drawn);
    }

    /// Plays what led to `tick` again when the camera has moved. False when that costs more than `most`: all stays as it was.
    fn look(&mut self, tick: u32, most: (u32, Duration)) -> bool {
        let from = self.scene.camera();
        if !self.steered || from == self.from || tick > self.tick {
            return true;
        }
        self.from = from;
        let first = self.saved.states[0].clone();
        let back = self.saved.before(tick.saturating_sub(CATCH_UP.0)).cloned().filter(|(t, _)| *t > 0);
        let (at, state) = back.clone().unwrap_or_else(|| first.clone());
        if tick - at > most.0 {
            self.stale = true;
            return false;
        }
        let saved = Saved { states: std::iter::once(first).chain(back).collect(), ..self.saved };
        let old = (self.tick, std::mem::replace(&mut self.state, state), std::mem::replace(&mut self.saved, saved));
        self.tick = at;
        let started = Instant::now();
        while self.tick < tick {
            if started.elapsed() >= most.1 {
                (self.tick, self.state, self.saved) = old;
                self.stale = true;
                return false;
            }
            self.step();
        }
        self.stale = false;
        true
    }

    fn go_to(&mut self, tick: u32) -> Result<(), String> {
        if tick == 0 && self.stale {
            self.saved.states.truncate(1);
            self.stale = false;
        }
        let saved = self.saved.before(tick).filter(|(t, _)| self.tick > tick || *t > self.tick).cloned();
        let from = saved.as_ref().map_or(self.tick, |(t, _)| *t);
        if tick.saturating_sub(from) > MAX_JUMP {
            return Err("That moment is too far from what was played.".into());
        }
        if let Some((t, state)) = saved {
            (self.tick, self.state) = (t, state);
        }
        while self.tick < tick {
            self.step();
        }
        Ok(())
    }

    fn step(&mut self) {
        if let Some(stop) = self.stop.filter(|s| s.at == self.tick) {
            self.state.stop(stop.how);
        }
        self.advance();
        self.tick += 1;
        self.saved.note(self.tick, &self.state);
    }

    fn advance(&mut self) {
        let dt = 1.0 / self.rate;
        if let Some(hero) = self.stand.hero.as_ref().and_then(|h| h.at(self.state.seconds() + dt)) {
            self.stand.points.iter().for_each(|p| self.state.pose(*p, &hero));
            let held = |s: &&Start| !self.hand.iter().any(|p| p.point == s.point);
            self.starts.iter().filter(held).filter_map(|s| s.along(&hero)).for_each(|s| self.state.place(&s));
        }
        self.state.step(dt, &self.drawn);
    }

    /// Plays the first seconds on a copy.
    fn probe(&mut self) -> Probe {
        const SECONDS: f32 = 5.0;
        const BUDGET: Duration = Duration::from_millis(300);
        let started = Instant::now();
        let first = self.state.clone();
        let mut p = Probe::default();
        let mut seen = Seen::default();
        let mut spread = Spread::default();
        let (mut tick, mut most_shown) = (0, 0.0_f32);
        // On a busy machine, what draws late needs longer.
        let patience = |p: &Probe| if p.most_drawn == 0 { BUDGET * 5 } else { BUDGET };
        while self.state.seconds() < SECONDS && started.elapsed() < patience(&p) {
            self.advance();
            self.draw();
            tick += 1;
            p.most_alive = p.most_alive.max(self.state.alive().iter().zip(&self.systems).filter(|(_, s)| s.seen).map(|(n, _)| n).sum());
            let (mut drawn, mut shown) = (0, 0.0);
            for (d, _) in self.drawn.iter().zip(&self.systems).filter(|(_, s)| s.seen) {
                p.broken |= d.broken() > 0;
                d.measure(|far, radius, opacity, near| {
                    drawn += 1;
                    p.reach = p.reach.max(far.min(f32::MAX));
                    shown += radius * opacity;
                    spread.add(far, radius * opacity);
                    seen.add(radius, radius * opacity, near);
                });
            }
            p.most_drawn = p.most_drawn.max(drawn);
            if shown > most_shown {
                (p.best, most_shown) = (tick, shown);
            }
            if self.state.is_finished() {
                p.ends = Some(self.state.seconds());
                break;
            }
        }
        p.remarks = self.state.remarks();
        p.remarks.extend(first.unnumbered());
        self.state = first;
        p.fits = (p.reach * 2.6).min(spread.most() * 3.2).clamp(6.0, 4000.0);
        p.distance = seen.stand(p.fits);
        p
    }
}

/// How much is drawn at which distance from the centre, in steps of an eighth of a power of two.
#[derive(Default)]
struct Spread(BTreeMap<i32, f32>);

impl Spread {
    fn add(&mut self, far: f32, weight: f32) {
        if far > 0.0 && far.is_finite() && weight.is_finite() {
            *self.0.entry((far.log2() * 8.0).ceil() as i32).or_default() += weight;
        }
    }

    /// Within this lies nearly all: a column to the sky that is soon gone does not count.
    fn most(&self) -> f32 {
        let wanted = self.0.values().sum::<f32>() * 0.9;
        let mut sum = 0.0;
        let edge = self.0.iter().find(|(_, w)| {
            sum += **w;
            sum >= wanted
        });
        edge.map_or(f32::INFINITY, |(step, _)| (*step as f32 / 8.0).exp2())
    }
}

fn named(o: &Off) -> Result<sim::Off, String> {
    let list = List::from_key(&o.list).ok_or_else(|| format!("{} is no list of an effect.", o.list))?;
    Ok((o.system, list, o.index))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::{Program, Sizes};
    use crate::testutil::{burst, effect, files, GLOW};

    #[test]
    fn what_takes_too_long_to_catch_up_with_starts_over() {
        let mut r = runner();
        let long = Duration::from_secs(3600);
        assert!(!r.catch_up(10, (100, Duration::ZERO)) && r.tick == 0);
        assert!(!r.catch_up(101, (100, long)) && r.tick == 0);
        assert!(r.catch_up(100, (100, long)) && r.tick == 100);
    }

    #[test]
    fn a_camera_that_moves_late_does_not_play_too_much_again() {
        let mut r = runner();
        (r.steered, r.saved.most) = (true, 2);
        r.go_to(9000).unwrap();
        let long = Duration::from_secs(3600);
        let states = |r: &Runner| r.saved.states.iter().map(|(t, _)| *t).collect::<Vec<_>>();
        let kept = states(&r);
        let turn = |r: &mut Runner, x| r.scene.look(Camera { eye: [x, 0.0, 0.0], forward: [-1.0, 0.0, 0.0], up: [0.0, 0.0, 1.0], wide: [1.0; 2] });
        for (n, most) in [(100, long), (100_000, Duration::ZERO)].into_iter().enumerate() {
            turn(&mut r, 100.0 + n as f32);
            assert!(!r.look(9000, most) && r.tick == 9000 && r.stale && states(&r) == kept, "all stays as it was");
            assert!(r.look(9000, most), "the same camera is not asked about twice");
            assert_eq!(r.frames(9000, 1).unwrap()[8..12], (1 | crate::packet::STALE).to_le_bytes(), "the page is told");
        }
        turn(&mut r, 300.0);
        assert!(r.look(9000, (100_000, long)) && r.tick == 9000 && !r.stale);
        turn(&mut r, 400.0);
        assert!(!r.look(9000, (100, long)));
        r.go_to(0).unwrap();
        assert!(!r.stale && states(&r) == [0], "from the start all goes by the camera of now");
    }

    fn runner() -> Runner {
        let file = s2_particle::ParticleFile::read(&effect(burst(5, GLOW))).unwrap();
        let program = Program::build(&file).unwrap();
        let source = Source::One { file: Box::new(file), program, sizes: Sizes::default() };
        let scene = Scene::new(files(burst(5, GLOW)));
        Runner::new(source, Vec::new(), Tables::stand_in(), Vec::new(), Stand::default(), scene).unwrap()
    }
}
