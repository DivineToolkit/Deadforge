//! A running effect on its own thread, alone or with the systems it starts. The page asks for frames by number; the
//! thread steps to them, or goes back to a saved state first.

use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use s2_particle::{List, ParticleFile};
use serde::Deserialize;

use crate::info::Probe;
use crate::open::Picture;
use crate::packet::{Frames, Head};
use crate::sim::{Cast, Drawn, Play, Point, Program, Sheets, Tables, Told, POINTS};
use crate::starts::Start;
use crate::{texture, Files};

/// A reply stops growing here; one frame always fits.
const MAX_REPLY: usize = 256 * 1024;
const MAX_FRAMES: u32 = 64;
const MAX_SAVED_BYTES: usize = 64 * 1024 * 1024;
/// Steps a jump may need from the nearest saved state.
const MAX_JUMP: u32 = 40_000;
const FIRST_RATE: f32 = 60.0;
const FIRST_CAST: Cast = Cast::Game(1);

const GONE: &str = "The simulation of this effect stopped because of a fault. Open the effect again.";

/// What the page can change while an effect plays; the effect starts over.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Change {
    /// Frames simulated a second.
    pub rate: Option<f32>,
    pub cast: Option<Cast>,
    /// Every control point that is placed by hand; the others are where they begin.
    pub points: Option<Vec<Placed>>,
    /// Every part that is turned off.
    pub off: Option<Vec<Off>>,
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

/// One system to run. Those that start others come before them.
pub(crate) struct System {
    pub file: ParticleFile,
    pub program: Program,
    pub sheets: Sheets,
    pub parent: Option<usize>,
    /// Seconds after the first one begins, or after the end when one above it is `at_end`.
    pub delay: f32,
    /// The one above starts it only when it is told to end.
    pub at_end: bool,
    /// What the numbers of its renderers begin with.
    pub first: usize,
}

enum Ask {
    Frames { from: u32, count: u32, reply: SyncSender<Result<Vec<u8>, String>> },
    Change { change: Change, reply: SyncSender<Result<u32, String>> },
    Stop { at: Option<u32>, reply: SyncSender<Result<u32, String>> },
}

/// Dropping it ends the thread.
pub struct Session {
    asks: SyncSender<Ask>,
    files: Arc<dyn Files>,
    pictures: Vec<Picture>,
}

impl Session {
    pub(crate) fn start(
        systems: Vec<System>,
        tables: Tables,
        starts: Vec<Start>,
        files: Arc<dyn Files>,
        pictures: Vec<Picture>,
    ) -> Result<(Session, Probe), String> {
        let (asks, waiting) = sync_channel(8);
        let (ready, probed) = sync_channel(1);
        let run = move || match Runner::new(systems, tables, starts) {
            Ok(mut r) => {
                if ready.send(Ok(r.probe())).is_ok() {
                    r.answer(&waiting);
                }
            }
            Err(e) => drop(ready.send(Err(e))),
        };
        std::thread::Builder::new().name("effect".into()).spawn(run).map_err(|e| format!("The simulation could not start: {e}"))?;
        let probe = probed.recv().map_err(|_| GONE.to_string())??;
        Ok((Session { asks, files, pictures }, probe))
    }

    /// Up to `count` frames from `from` on, fewer when they are large: see [`crate::packet`].
    pub fn frames(&self, from: u32, count: u32) -> Result<Vec<u8>, String> {
        self.ask(|reply| Ask::Frames { from, count, reply })
    }

    /// Starts the effect over with other settings; returns the number its frames carry from now on.
    pub fn change(&self, change: Change) -> Result<u32, String> {
        self.ask(|reply| Ask::Change { change, reply })
    }

    /// Tells the effect to end at frame `at`, as the game does when an ability is over, or not at all. Returns the number
    /// its frames carry from now on.
    pub fn stop(&self, at: Option<u32>) -> Result<u32, String> {
        self.ask(|reply| Ask::Stop { at, reply })
    }

    /// A texture of [`crate::EffectInfo::textures`], no side longer than `most`.
    pub fn texture(&self, index: usize, most: u32) -> Result<Vec<u8>, String> {
        match self.pictures.get(index).ok_or("The effect has no such texture.")? {
            Picture::File(name) => texture::packet(&self.files.read(name)?, most).map_err(|e| format!("{name}: {e}")),
            Picture::Gradient(row) => Ok(texture::row_packet(&row[..])),
        }
    }

    fn ask<T>(&self, ask: impl FnOnce(SyncSender<Result<T, String>>) -> Ask) -> Result<T, String> {
        let (reply, answer) = sync_channel(1);
        self.asks.send(ask(reply)).map_err(|_| GONE.to_string())?;
        answer.recv().map_err(|_| GONE.to_string())?
    }
}

/// States to go back to: the start, then one every so many frames, fewer as the memory fills.
struct Saved {
    states: Vec<(u32, State)>,
    every: u32,
    most: usize,
}

impl Saved {
    fn new(start: State, max_particles: usize) -> Saved {
        // About what one particle takes with all its attributes.
        let each = start.plays.len() * 16 * 1024 + max_particles * 1024;
        Saved { states: vec![(0, start)], every: 30, most: (MAX_SAVED_BYTES / each).clamp(2, 600) }
    }

    fn note(&mut self, tick: u32, state: &State) {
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
    fn before(&self, tick: u32) -> Option<&(u32, State)> {
        self.states.iter().rev().find(|(t, _)| *t <= tick)
    }
}

/// Every system at one moment.
#[derive(Clone)]
struct State {
    plays: Vec<Play>,
    /// The control points each system last got from the one that started it.
    given: Vec<Vec<Point>>,
    /// Which systems wait for the end.
    waits: Vec<bool>,
    /// Seconds simulated.
    at: f32,
    /// When it was told to end.
    ended: Option<f32>,
}

impl State {
    fn new(systems: &[System], programs: &[Program], tables: &Tables, cast: Cast, starts: &[Start], hand: &[Placed]) -> Result<State, String> {
        let mut plays = Vec::with_capacity(systems.len());
        for (i, program) in programs.iter().enumerate() {
            plays.push(Play::new(program, tables, cast.of(i))?);
        }
        if let Some(first) = plays.first_mut() {
            // The game always says where an effect stands.
            first.place(0, [0.0; 3], [0.0; 3]);
            starts.iter().for_each(|s| first.place(s.point, s.at, s.angles));
            for p in hand {
                let angles = starts.iter().find(|s| s.point == p.point).map_or([0.0; 3], |s| s.angles);
                first.place(p.point, p.at, angles);
            }
        }
        let given = systems.iter().map(|s| if s.parent.is_some() { vec![Point::default(); POINTS] } else { Vec::new() }).collect();
        let mut waits: Vec<bool> = Vec::with_capacity(systems.len());
        for s in systems {
            waits.push(s.at_end || s.parent.and_then(|p| waits.get(p)).is_some_and(|w| *w));
        }
        Ok(State { plays, given, waits, at: 0.0, ended: None })
    }

    /// Seconds since the clock of system `i` began; `None` for one that waits for the end.
    fn age(&self, i: usize, systems: &[System]) -> Option<f32> {
        if self.waits.get(i).is_none_or(|w| *w) {
            return None;
        }
        let mut at = Some(i);
        while let Some(s) = at.and_then(|i| systems.get(i)) {
            if s.at_end {
                return self.ended.map(|e| self.at - e);
            }
            at = s.parent;
        }
        Some(self.at)
    }

    /// Tells the first system to end; the others hear of it from the one that started them.
    fn stop(&mut self, systems: &[System], dt: f32) {
        enum Heard {
            Stop(Told),
            Start(Told),
        }
        self.ended = Some(self.at);
        let mut heard: Vec<Option<Heard>> = Vec::with_capacity(systems.len());
        for (i, s) in systems.iter().enumerate() {
            let is_early = self.age(i, systems).is_some_and(|age| s.delay > age + dt * 0.5);
            let Some(play) = self.plays.get_mut(i) else { break };
            let new = match (s.parent.map(|p| heard.get(p).and_then(Option::as_ref)), s.at_end) {
                (None, _) => Some(Heard::Stop(play.stop())),
                (Some(Some(Heard::Stop(told))), false) if is_early => {
                    // Stopped before its time is 0, it never emits.
                    self.waits.iter_mut().skip(i).take(1).for_each(|w| *w = true);
                    Some(Heard::Stop(*told))
                }
                (Some(Some(Heard::Stop(told))), false) => Some(Heard::Stop(play.stop_as(*told))),
                (Some(Some(Heard::Stop(told))), true) => {
                    play.start_ending(*told, true);
                    Some(Heard::Start(*told))
                }
                (Some(Some(Heard::Start(told))), false) => {
                    play.start_ending(*told, false);
                    Some(Heard::Start(*told))
                }
                _ => None,
            };
            if let (Some(Heard::Start(_)), Some(w)) = (&new, self.waits.get_mut(i)) {
                *w = false;
            }
            heard.push(new);
        }
    }

    fn step(&mut self, systems: &[System], dt: f32) {
        for (i, s) in systems.iter().enumerate() {
            if self.age(i, systems).is_none_or(|age| s.delay > age + dt * 0.5) {
                continue;
            }
            let (before, now) = self.plays.split_at_mut(i);
            let (Some(play), Some(given)) = (now.first_mut(), self.given.get_mut(i)) else { continue };
            if let Some(parent) = s.parent.and_then(|p| before.get(p)) {
                play.follow(parent, given);
            }
            play.step(dt);
        }
        self.at += dt;
    }

    fn seconds(&self) -> f32 {
        match self.plays.as_slice() {
            [one] => one.seconds(),
            _ => self.at,
        }
    }

    fn is_finished(&self, systems: &[System]) -> bool {
        self.plays.iter().zip(systems).enumerate().all(|(i, (p, s))| self.age(i, systems).is_none_or(|age| s.delay < age && p.is_finished()))
    }
}

struct Runner {
    systems: Vec<System>,
    /// The systems' programs without the parts that are off.
    programs: Vec<Program>,
    tables: Tables,
    starts: Vec<Start>,
    /// Points placed by hand.
    hand: Vec<Placed>,
    rate: f32,
    cast: Cast,
    generation: u32,
    tick: u32,
    /// The frame at which it is told to end.
    stop: Option<u32>,
    state: State,
    saved: Saved,
    drawn: Vec<Drawn>,
}

impl Runner {
    fn new(systems: Vec<System>, tables: Tables, starts: Vec<Start>) -> Result<Runner, String> {
        let programs: Vec<Program> = systems.iter().map(|s| s.program.clone()).collect();
        let state = State::new(&systems, &programs, &tables, FIRST_CAST, &starts, &[])?;
        let saved = Saved::new(state.clone(), most(&programs));
        let drawn = systems.iter().map(|s| Drawn::new(s.sheets.clone())).collect();
        Ok(Runner {
            systems,
            programs,
            tables,
            starts,
            hand: Vec::new(),
            rate: FIRST_RATE,
            cast: FIRST_CAST,
            generation: 0,
            tick: 0,
            stop: None,
            state,
            saved,
            drawn,
        })
    }

    fn answer(&mut self, asks: &Receiver<Ask>) {
        while let Ok(ask) = asks.recv() {
            // The page may have left meanwhile.
            match ask {
                Ask::Frames { from, count, reply } => drop(reply.send(self.frames(from, count))),
                Ask::Change { change, reply } => drop(reply.send(self.change(change))),
                Ask::Stop { at, reply } => drop(reply.send(self.stop(at))),
            }
        }
    }

    fn change(&mut self, change: Change) -> Result<u32, String> {
        let rate = change.rate.unwrap_or(self.rate);
        if !(10.0..=1000.0).contains(&rate) {
            return Err("The preview runs 10 to 1000 frames a second.".into());
        }
        let cast = change.cast.unwrap_or(self.cast);
        let programs = match &change.off {
            Some(off) => self.systems.iter().enumerate().map(|(i, s)| without(i, s, off)).collect::<Result<_, _>>()?,
            None => self.programs.clone(),
        };
        let hand = change.points.unwrap_or_else(|| self.hand.clone());
        let state = State::new(&self.systems, &programs, &self.tables, cast, &self.starts, &hand)?;
        self.saved = Saved::new(state.clone(), most(&programs));
        (self.rate, self.cast, self.tick, self.state, self.programs, self.hand) = (rate, cast, 0, state, programs, hand);
        // The same frame is another moment now.
        self.stop = self.stop.filter(|_| change.rate.is_none());
        self.generation = self.generation.wrapping_add(1);
        Ok(self.generation)
    }

    fn stop(&mut self, at: Option<u32>) -> Result<u32, String> {
        // What was played after either moment no longer counts.
        let kept = self.stop.into_iter().chain(at).min().unwrap_or(0);
        self.saved.states.retain(|(t, _)| *t <= kept);
        if self.tick > kept {
            let Some((t, state)) = self.saved.before(kept).cloned() else { return Err(GONE.into()) };
            (self.tick, self.state) = (t, state);
        }
        self.stop = at;
        self.generation = self.generation.wrapping_add(1);
        Ok(self.generation)
    }

    fn frames(&mut self, from: u32, count: u32) -> Result<Vec<u8>, String> {
        self.go_to(from)?;
        let mut out = Frames::new(self.generation);
        for i in 0..count.clamp(1, MAX_FRAMES) {
            if i > 0 {
                if out.len() >= MAX_REPLY {
                    break;
                }
                self.step();
            }
            self.draw();
            let alive: Vec<usize> = self.state.plays.iter().map(Play::alive).collect();
            let (drawn, systems) = (&self.drawn, &self.systems);
            let write = |o: &mut Vec<u8>| drawn.iter().zip(systems).map(|(d, s)| d.write(s.first, o)).sum();
            let broken = drawn.iter().map(Drawn::broken).sum();
            let ended = self.state.is_finished(systems);
            out.add(&Head { tick: self.tick, seconds: self.state.seconds(), alive: &alive, ended, broken }, write);
        }
        Ok(out.finish())
    }

    fn draw(&mut self) {
        self.state.plays.iter().zip(&mut self.drawn).for_each(|(p, d)| p.draw(d));
    }

    fn go_to(&mut self, tick: u32) -> Result<(), String> {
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
        if self.stop == Some(self.tick) {
            self.state.stop(&self.systems, 1.0 / self.rate);
        }
        self.state.step(&self.systems, 1.0 / self.rate);
        self.tick += 1;
        self.saved.note(self.tick, &self.state);
    }

    /// Plays the first seconds on a copy.
    fn probe(&mut self) -> Probe {
        const SECONDS: f32 = 5.0;
        const BUDGET: Duration = Duration::from_millis(300);
        let started = Instant::now();
        let first = self.state.clone();
        let mut p = Probe::default();
        // Radius over distance at which fading for being near starts.
        let mut unfaded = 0.0_f32;
        let (mut tick, mut most_shown) = (0, 0.0_f32);
        while self.state.seconds() < SECONDS && started.elapsed() < BUDGET {
            self.state.step(&self.systems, 1.0 / self.rate);
            self.draw();
            tick += 1;
            p.most_alive = p.most_alive.max(self.state.plays.iter().map(Play::alive).sum());
            let (mut drawn, mut shown) = (0, 0.0);
            for d in &self.drawn {
                p.lit |= d.is_lit();
                p.broken |= d.broken() > 0;
                d.measure(|far, radius, opacity, start| {
                    drawn += 1;
                    p.reach = p.reach.max(far);
                    shown += radius * opacity;
                    if start > 0.0 {
                        unfaded = unfaded.max(radius / start);
                    }
                });
            }
            p.most_drawn = p.most_drawn.max(drawn);
            if shown > most_shown {
                (p.best, most_shown) = (tick, shown);
            }
            if self.state.is_finished(&self.systems) {
                p.ends = Some(self.state.seconds());
                break;
            }
        }
        self.state = first;
        p.distance = (p.reach * 2.6).max(unfaded).clamp(40.0, 4000.0);
        p
    }
}

fn most(programs: &[Program]) -> usize {
    programs.iter().map(Program::max_particles).sum()
}

fn without(i: usize, s: &System, off: &[Off]) -> Result<Program, String> {
    let of = |o: &Off| List::from_key(&o.list).map(|l| (l, o.index)).ok_or_else(|| format!("{} is no list of an effect.", o.list));
    let off: Vec<(List, usize)> = off.iter().filter(|o| o.system == i).map(of).collect::<Result<_, _>>()?;
    if off.is_empty() {
        return Ok(s.program.clone());
    }
    Program::without(&s.file, &off)
}
