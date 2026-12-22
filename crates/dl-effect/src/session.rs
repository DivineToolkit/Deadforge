//! A running effect on its own thread. The page asks for frames by number; the thread steps to them, or goes back to a
//! saved state first.

use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::info::Probe;
use crate::packet::Frames;
use crate::sim::{Cast, Drawn, Play, Program, Sheets, Tables};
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
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Change {
    /// Frames simulated a second.
    pub rate: Option<f32>,
    pub cast: Option<Cast>,
}

enum Ask {
    Frames { from: u32, count: u32, reply: SyncSender<Result<Vec<u8>, String>> },
    Change { change: Change, reply: SyncSender<Result<u32, String>> },
}

/// Dropping it ends the thread.
pub struct Session {
    asks: SyncSender<Ask>,
    files: Arc<dyn Files>,
    textures: Vec<String>,
}

impl Session {
    pub(crate) fn start(program: Program, tables: Tables, sheets: Sheets, files: Arc<dyn Files>, textures: Vec<String>) -> Result<(Session, Probe), String> {
        let (asks, waiting) = sync_channel(8);
        let (ready, probed) = sync_channel(1);
        let run = move || match Runner::new(program, tables, sheets) {
            Ok(mut r) => {
                if ready.send(Ok(r.probe())).is_ok() {
                    r.answer(&waiting);
                }
            }
            Err(e) => drop(ready.send(Err(e))),
        };
        std::thread::Builder::new().name("effect".into()).spawn(run).map_err(|e| format!("The simulation could not start: {e}"))?;
        let probe = probed.recv().map_err(|_| GONE.to_string())??;
        Ok((Session { asks, files, textures }, probe))
    }

    /// Up to `count` frames from `from` on, fewer when they are large: see [`crate::packet`].
    pub fn frames(&self, from: u32, count: u32) -> Result<Vec<u8>, String> {
        self.ask(|reply| Ask::Frames { from, count, reply })
    }

    /// Starts the effect over with other settings; returns the number its frames carry from now on.
    pub fn change(&self, change: Change) -> Result<u32, String> {
        self.ask(|reply| Ask::Change { change, reply })
    }

    /// A texture of [`crate::EffectInfo::textures`].
    pub fn texture(&self, index: usize) -> Result<Vec<u8>, String> {
        let name = self.textures.get(index).ok_or("The effect has no such texture.")?;
        texture::packet(&self.files.read(name)?).map_err(|e| format!("{name}: {e}"))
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
        let each = 16 * 1024 + max_particles * 1024;
        Saved { states: vec![(0, start)], every: 30, most: (MAX_SAVED_BYTES / each).clamp(2, 600) }
    }

    fn note(&mut self, tick: u32, play: &Play) {
        if !tick.is_multiple_of(self.every) || self.states.last().is_some_and(|(t, _)| *t >= tick) {
            return;
        }
        self.states.push((tick, play.clone()));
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

struct Runner {
    program: Program,
    tables: Tables,
    rate: f32,
    cast: Cast,
    generation: u32,
    tick: u32,
    play: Play,
    saved: Saved,
    drawn: Drawn,
}

impl Runner {
    fn new(program: Program, tables: Tables, sheets: Sheets) -> Result<Runner, String> {
        let play = Play::new(&program, &tables, FIRST_CAST)?;
        let saved = Saved::new(play.clone(), program.max_particles());
        Ok(Runner { program, tables, rate: FIRST_RATE, cast: FIRST_CAST, generation: 0, tick: 0, play, saved, drawn: Drawn::new(sheets) })
    }

    fn answer(&mut self, asks: &Receiver<Ask>) {
        while let Ok(ask) = asks.recv() {
            // The page may have left meanwhile.
            match ask {
                Ask::Frames { from, count, reply } => drop(reply.send(self.frames(from, count))),
                Ask::Change { change, reply } => drop(reply.send(self.change(change))),
            }
        }
    }

    fn change(&mut self, change: Change) -> Result<u32, String> {
        let rate = change.rate.unwrap_or(self.rate);
        if !(10.0..=1000.0).contains(&rate) {
            return Err("The preview runs 10 to 1000 frames a second.".into());
        }
        let cast = change.cast.unwrap_or(self.cast);
        let play = Play::new(&self.program, &self.tables, cast)?;
        self.saved = Saved::new(play.clone(), self.program.max_particles());
        (self.rate, self.cast, self.tick, self.play) = (rate, cast, 0, play);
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
            self.play.draw(&mut self.drawn);
            let drawn = &self.drawn;
            out.add(self.tick, self.play.seconds(), self.play.alive(), self.play.is_finished(), |o| drawn.write(o));
        }
        Ok(out.finish())
    }

    fn go_to(&mut self, tick: u32) -> Result<(), String> {
        let saved = self.saved.before(tick).filter(|(t, _)| self.tick > tick || *t > self.tick).cloned();
        let from = saved.as_ref().map_or(self.tick, |(t, _)| *t);
        if tick.saturating_sub(from) > MAX_JUMP {
            return Err("That moment is too far from what was played.".into());
        }
        if let Some((t, play)) = saved {
            (self.tick, self.play) = (t, play);
        }
        while self.tick < tick {
            self.step();
        }
        Ok(())
    }

    fn step(&mut self) {
        self.play.step(1.0 / self.rate);
        self.tick += 1;
        self.saved.note(self.tick, &self.play);
    }

    /// Plays the first seconds on a copy.
    fn probe(&mut self) -> Probe {
        const SECONDS: f32 = 5.0;
        const BUDGET: Duration = Duration::from_millis(300);
        let started = Instant::now();
        let mut play = self.play.clone();
        let mut p = Probe::default();
        // Radius over distance at which fading for being near starts.
        let mut unfaded = 0.0_f32;
        while play.seconds() < SECONDS && started.elapsed() < BUDGET {
            play.step(1.0 / self.rate);
            play.draw(&mut self.drawn);
            p.most_alive = p.most_alive.max(play.alive());
            p.lit |= self.drawn.is_lit();
            let mut drawn = 0;
            self.drawn.measure(|far, radius, start| {
                drawn += 1;
                p.reach = p.reach.max(far);
                if start > 0.0 {
                    unfaded = unfaded.max(radius / start);
                }
            });
            p.most_drawn = p.most_drawn.max(drawn);
            if play.is_finished() {
                p.ends = Some(play.seconds());
                break;
            }
        }
        p.distance = (p.reach * 2.6).max(unfaded).clamp(40.0, 4000.0);
        p
    }
}
