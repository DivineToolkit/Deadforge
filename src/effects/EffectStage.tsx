// The viewport of the Effects page with the controls below it.
import { useEffect, useRef, useState } from "react";
import { Crosshair, Dices, Grid3x3, MapPin, Moon, Pause, Play, Repeat, RotateCcw, SkipBack, SlidersHorizontal, Square, StepBack, StepForward, Sun, User } from "lucide-react";
import Popover from "../components/Popover";
import CastField, { LAST_CAST } from "./CastField";
import { changeEffect, fetchFrames, fetchModel, fetchMotion, fetchParts, fetchTexture, stopEffect, type Change, type Ending, type Off } from "./api";
import { enter, follow, momentOf, type Moment } from "./change";
import { brokenText, endedText, farText, needsBackdrop, quietText, tinyText, whyNotOver, type EffectInfo, type Playable, type Vec3 } from "./info";
import type { Live } from "./live";
import { drawnIn } from "./packet";
import { Player, sliderEnd } from "./player";
import { placedPoints, pointRows, pointSource, type Hand } from "./points";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { farthest, type Fit } from "./fit";
import { BACKDROPS, EffectScene, type Backdrop, type Light } from "./scene";
import { grouped } from "../lib/numbers";

const RATES = [30, 60, 144, 240, 360, 600];
const SPEEDS = [0.1, 0.25, 0.5, 1, 2];
/** Seconds between two updates of the numbers below the picture. */
const HUD = 0.1;
/** Seconds between two changes while a control point is dragged, and how long the page says that it starts over. */
const [SETTLE, SAID] = [0.25, 3];
/** Seconds without a picture before a word is said about it. */
const QUIET = 1;
/** Frames a second of the first look at an effect. */
const PROBED = 60;
/** Seconds after the end at which the page stops waiting: some effects never finish. */
const PATIENCE = 10;

type Hud = { tick: number; seconds: number; alive: number; drawn: number; slow: boolean; broken: boolean; fault: string | null; playing: boolean; reached: number; over: number; stale: boolean; quiet: boolean; ended: boolean };
const EMPTY: Hud = { tick: 0, seconds: 0, alive: 0, drawn: 0, slow: false, broken: false, fault: null, playing: true, reached: 0, over: Infinity, stale: false, quiet: false, ended: false };

const text = (e: unknown) => String(e instanceof Error ? e.message : e);

type Props = {
  info: Playable;
  /** The parts of the one system that plays; null for several. */
  alone: EffectInfo | null;
  active: boolean;
  busy: boolean;
  /** `info` is what played before, changed: the view and the moment stay. */
  again: boolean;
  /** Places the next change brings, all to be seen. */
  fit: { current: Fit | null };
  /** Why it cannot be opened as it is now; the picture is the last one of what it was. */
  gone: string | null;
  /** Why there is nothing to see. */
  none: string | null;
  /** Some of what the game draws in it is not drawn here. */
  lacks: boolean;
  /** Its end here says nothing of the game: it was changed by hand, some of it does not run here, or the game may never play it. */
  unsure: boolean;
  /** Whether a renderer is drawn. */
  seen: (renderer: number) => boolean;
  off: Off[];
  hand: Hand;
  place: (point: number, at: Vec3) => void;
  /** The frame at which the effect is told to end. */
  ends: number | null;
  setEnds: (tick: number | null) => void;
  /** The random values come from a seed, not as the game deals them. */
  seeded: boolean;
  setSeeded: (on: boolean) => void;
  /** Plays one that cannot be as in the game, with other numbers. */
  playAnyway: () => void;
  /** Takes the particles alive in each system. */
  live: Live<number[]>;
  /** A value that is no number came up while it played. */
  onBroken: () => void;
};

export default function EffectStage({ info, alone, active, busy, again: kept, fit, gone, none, lacks, unsure, seen, off: without, hand, place, ends, setEnds, seeded, setSeeded, playAnyway, live: alive, onBroken }: Props) {
  const host = useRef<HTMLDivElement>(null);
  const scene = useRef<EffectScene | null>(null);
  const player = useRef<Player | null>(null);
  const [hud, setHud] = useState<Hud>(EMPTY);
  const [fault, setFault] = useState<string | null>(null);
  /** Its textures are on their way; nothing can be played yet. */
  const [loading, setLoading] = useState(false);
  const [rate, setRate] = useState(60);
  const [speed, setSpeed] = useState(1);
  /** An effect that has ended starts over by itself; the game plays it once. */
  const [loop, setLoop] = useState(false);
  const [cast, setCast] = useState(1);
  /** Null: the one the effect shows best on. */
  const [chosen, setChosen] = useState<Backdrop | null>(null);
  const [best, setBest] = useState<Backdrop>("dark");
  const backdrop = chosen ?? best;
  const [grid, setGrid] = useState(true);
  const [exposure, setExposure] = useState(1);
  const [light, setLight] = useState<Light>("map");
  const [marks, setMarks] = useState(true);
  const rows = pointRows(info, hand).filter((r) => r.is_place && (r.point > 0 || r.byHand));
  const places = useRef(rows);
  places.current = rows;
  const pins = useRef(new Map<number, HTMLElement>());
  const session = info.session;
  const watches = useRef(false);
  watches.current = info.watches;
  /** Why it still runs long after its end. */
  const [stuck, setStuck] = useState<string | null>(null);
  const [how, setHow] = useState<Ending>("full");
  const waiting = useRef<{ until: number; alone: EffectInfo | null } | null>(null);
  useEffect(() => {
    waiting.current = ends == null ? null : { until: ends + PATIENCE * rate, alone };
    setStuck(null);
  }, [ends, rate, alone]);
  // Opening another effect closes this one at once.
  const closing = useRef(busy);
  closing.current = busy || !!gone;

  useEffect(() => {
    let s: EffectScene;
    try {
      s = new EffectScene(host.current!);
    } catch (e) {
      setFault(`The picture cannot be drawn on this computer: ${text(e)}`);
      return;
    }
    scene.current = s;
    return () => {
      scene.current = null;
      s.dispose();
    };
  }, []);
  useEffect(() => void scene.current?.backdrop(backdrop), [backdrop]);
  useEffect(() => void scene.current?.floor(grid), [grid]);
  // Only effects that look at a hero show one.
  const model = info.on_hero && info.hero && !info.hero.fault ? info.hero.model : null;
  const [person, setPerson] = useState(true);
  const [unseen, setUnseen] = useState<string | null>(null);
  // One that failed is tried again with the next effect: a mod may be open by then.
  const [tries, setTries] = useState(0);
  useEffect(() => {
    if (unseen) setTries((n) => n + 1);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [session]);
  useEffect(() => {
    setUnseen(null);
    if (!model || !person) return;
    let live = true;
    void fetchModel(model)
      .then((glb) => new GLTFLoader().parseAsync(glb, ""))
      .then((g) => live && scene.current?.stands(g.scene))
      .catch((e) => live && setUnseen(text(e)));
    return () => {
      live = false;
      scene.current?.stands(null);
    };
  }, [model, person, tries]);
  // It stands as the effect has it.
  useEffect(() => {
    if (session == null || !model || !person) return;
    let live = true;
    void fetchMotion(session)
      .then((m) => live && scene.current?.moves(m))
      .catch((e) => live && setUnseen(text(e)));
    return () => {
      live = false;
      scene.current?.moves(null);
    };
  }, [session, model, person]);
  useEffect(() => void scene.current?.exposure(exposure), [exposure]);
  useEffect(() => void scene.current?.lit(light), [light]);
  useEffect(() => {
    if (player.current) player.current.speed = speed;
  }, [speed, info]);
  useEffect(() => void scene.current?.only(seen), [seen, info]);

  // Changes go one at a time, each seen before the next; of those that wait only the newest counts.
  const now = useRef({ session, cast, seeded, without, hand, ends, how, speed, loop });
  now.current = { session, cast, seeded, without, hand, ends, how, speed, loop };
  /** The camera the last frames were asked for with. */
  const asked = useRef("");
  const next = useRef<Partial<Change> | null>(null);
  /** A change made it start over. */
  const [again, setAgain] = useState(0);
  useEffect(() => {
    if (!again) return;
    const timer = setTimeout(() => setAgain(0), SAID * 1000);
    return () => clearTimeout(timer);
  }, [again]);
  const sending = useRef(false);
  /** The frame the time slider was dragged to last. */
  const wish = useRef<number | null>(null);
  const drain = async () => {
    if (sending.current) return;
    sending.current = true;
    while (next.current && player.current) {
      const [p, change] = [player.current, next.current];
      next.current = null;
      try {
        const { session, cast, seeded } = now.current;
        const near = await follow(p, change.rate, (shown) => changeEffect(session!, { cast, seeded, ...change, shown }), () => player.current === p);
        if (player.current !== p) continue;
        setFault(null);
        setAgain((n) => (near ? 0 : n + 1));
        while (player.current === p && p.waits) await new Promise(requestAnimationFrame);
      } catch (e) {
        if (player.current === p) setFault(text(e));
      }
    }
    sending.current = false;
  };
  const send = (change: Partial<Change>) => {
    next.current = { ...next.current, ...change };
    void drain();
  };

  // Another effect: its pictures first, then it plays from the start. A changed one goes on where it was.
  const moment = useRef<Moment | null>(null);
  useEffect(() => {
    let live = true;
    const was = kept ? moment.current : null;
    next.current = null;
    setAgain(0);
    setFault(null);
    if (!was) {
      moment.current = null;
      setHud(EMPTY);
      alive.set([]);
      changed.current = false;
      setRate(60);
      setCast(1);
      scene.current?.clear();
      setLoading(session != null);
    }
    if (session == null) return void scene.current?.clear();
    const missed: string[] = [];
    const lost = (e: unknown) => (missed.push(text(e)), null);
    // The frame that shows the most tells which background it needs.
    const full = !was && info.probe?.most_drawn ? fetchFrames(session, info.probe.best, 1).then((f) => f.frames[0] ?? null, () => null) : null;
    const load = Promise.all(info.textures.map((t, i) => (t.error ? null : fetchTexture(session, i).catch(lost))));
    const models = Promise.all(info.models.map((_, i) => fetchParts(session, i).catch(lost)));
    // The new session knows nothing yet of what was set by hand.
    const send = async (was: Moment) => {
      const { cast, seeded, without, hand, ends, how } = now.current;
      const all = { rate: was.rate, cast, seeded, points: placedPoints(hand), off: without };
      if (ends != null) {
        await changeEffect(session, all);
        await stopEffect(session, ends, how);
      }
      return changeEffect(session, { ...all, shown: was.shown });
    };
    void Promise.all([load, models, full]).then(async ([textures, models, full]) => {
      const s = scene.current;
      if (!live || !s) return;
      let camera = s.view();
      const p = new Player((from, count, again) => {
        if (!again) camera = s.view();
        // Frames ahead of a paused one do not count: the one shown was not asked for with this camera.
        if (p.playing || from <= p.tick) asked.current = String(Object.values(camera));
        return fetchFrames(session, from, count, camera);
      });
      const stage = { load: () => s.load(info, textures, models), show: s.show.bind(s), aim: s.aim.bind(s) };
      try {
        const near = await enter(stage, p, info.probe, was, send, () => new Promise(requestAnimationFrame), () => live);
        if (!live) return;
        if (was && fit.current) s.widen(Math.max(info.probe?.distance ?? 0, farthest(fit.current, info.points)));
        fit.current = null;
        // A change may make it dark, but the background does not jump back and forth while somebody edits.
        const frame = was ? p.frame : full;
        const ground = frame ? s.clearest(frame) : "dark";
        setBest((old) => (was && old === "grey" ? old : ground));
        setAgain(near ? 0 : 1);
      } catch (e) {
        if (live) setFault(`The effect cannot be drawn: ${text(e)}`);
        return;
      } finally {
        if (live) setLoading(false);
      }
      if (missed.length) setFault(missed[0]);
      p.speed = now.current.speed;
      p.loop = now.current.loop;
      player.current = p;
      void drain();
    });
    return () => {
      live = false;
      if (player.current) moment.current = momentOf(player.current, info.probe, was);
      player.current = wish.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [info]);

  // Parts turned off and points moved by hand.
  const changed = useRef(false);
  const before = useRef(hand);
  useEffect(() => {
    const dragged = before.current !== hand;
    before.current = hand;
    if (!changed.current && !without.length && !Object.keys(hand).length) return;
    changed.current = true;
    const go = () => send({ off: without, points: placedPoints(hand) });
    if (!dragged) return void go();
    // While a point is dragged the old one plays on, or one that starts over would show only its first frame.
    const timer = setTimeout(go, SETTLE * 1000);
    return () => clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [without, hand]);

  // The clock runs only while the page is seen.
  useEffect(() => {
    if (!active) return;
    let [frame, last, since, quiet] = [0, performance.now(), HUD, 0];
    const run = (now: number) => {
      frame = requestAnimationFrame(run);
      // After a pause of the window the effect goes on where it was.
      const passed = Math.min(0.1, (now - last) / 1000);
      last = now;
      since += passed;
      const [p, s] = [player.current, scene.current];
      if (!s) return;
      // Of the moments a drag asks for, only the newest is played to.
      if (p && wish.current != null && !p.waits) {
        p.seek(wish.current);
        wish.current = null;
      }
      if (!closing.current && p?.advance(passed)) s.show(p.frame);
      if (watches.current && p && !p.playing && !p.waits && !closing.current && asked.current !== String(Object.values(s.view()))) p.refresh();
      s.draw();
      for (const r of places.current) {
        const pin = pins.current.get(r.point);
        const at = pin && s.project(r.at);
        if (pin) pin.style.visibility = at ? "visible" : "hidden";
        if (pin && at) pin.style.transform = `translate(${at[0]}px, ${at[1]}px)`;
      }
      if (!p || closing.current || since < HUD) return;
      const f = p.frame;
      quiet = f && !drawnIn(f) && !f.lights.length ? quiet + since : 0;
      since = 0;
      const w = waiting.current;
      if (w && f && f.tick >= w.until && !f.finished && p.playing) {
        // Once: who plays on wants to see more.
        waiting.current = null;
        p.playing = false;
        setStuck(whyNotOver(w.alone, f.alive));
      }
      alive.set(f?.systems ?? []);
      if (f?.broken) onBroken();
      const next: Hud = {
        tick: wish.current ?? (p.waits ? p.tick : (f?.tick ?? 0)),
        seconds: f?.time ?? 0,
        alive: f?.alive ?? 0,
        drawn: f ? drawnIn(f) : 0,
        slow: p.slow,
        broken: !!f?.broken,
        fault: p.fault,
        playing: p.playing,
        reached: p.reached,
        over: p.over,
        stale: p.stale,
        quiet: quiet >= QUIET,
        ended: p.ended,
      };
      setHud((old) => ((Object.keys(next) as (keyof Hud)[]).every((k) => old[k] === next[k]) ? old : next));
    };
    frame = requestAnimationFrame(run);
    return () => cancelAnimationFrame(frame);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active]);

  const toggle = () => {
    const p = player.current;
    if (!p) return;
    setStuck(null);
    if (p.ended) p.restart();
    else p.playing = !p.playing;
    setHud((h) => ({ ...h, playing: p.playing }));
  };
  const step = (by: number) => {
    wish.current = null;
    player.current?.step(by);
  };
  const restart = () => {
    wish.current = null;
    player.current?.restart();
  };
  const repeat = () => {
    setLoop(!loop);
    const p = player.current;
    if (!p) return;
    if (p.ended) restart();
    p.loop = !loop;
  };
  const change = (to: { rate?: number; cast?: number; seeded?: boolean }) => {
    if (!player.current || session == null) return;
    if (to.rate) setRate(to.rate);
    if (to.cast != null) setCast(to.cast);
    if (to.seeded != null) setSeeded(to.seeded);
    // The same frame is another moment at another rate.
    if (to.rate) setEnds(null);
    send({ cast, seeded, ...to });
  };
  const stop = async (at: number | null, ending: Ending = "full") => {
    const p = player.current;
    if (!p || session == null) return;
    try {
      const generation = await stopEffect(session, at, ending);
      if (player.current !== p) return;
      setEnds(at);
      setHow(ending);
      if (at != null) p.playing = true;
      // Without an end it goes on from where it was told to, as what came after is another moment.
      p.changed(generation, at ?? Math.min(p.tick, ends ?? 0));
    } catch (e) {
      setFault(text(e));
    }
  };
  const drag = (e: React.PointerEvent<HTMLElement>, point: number) => {
    const row = places.current.find((r) => r.point === point);
    if (!row || !scene.current || !e.currentTarget.hasPointerCapture(e.pointerId)) return;
    const box = host.current!.getBoundingClientRect();
    const to = scene.current.unproject(e.clientX - box.left, e.clientY - box.top, row.at);
    place(point, to.map((v) => Math.round(v * 10) / 10) as Vec3);
  };
  const keys = (e: React.KeyboardEvent) => {
    if ((e.target as HTMLElement).closest("button, input, select")) return;
    const act = ({ " ": toggle, ",": () => step(-1), ".": () => step(1), r: restart } as Record<string, () => void>)[e.key];
    if (!act || e.ctrlKey || e.metaKey || e.altKey) return;
    e.preventDefault();
    act();
  };

  const runsOn = info.probe?.ends == null && hud.over === Infinity;
  const [held, setHeld] = useState<number | null>(null);
  const seconds = info.probe?.ends ?? sliderEnd(hud.reached, hud.over, held);
  const end = Math.max(1, Math.round(seconds * rate));
  // The button may be let go anywhere.
  const hold = () => {
    setHeld(seconds);
    const letGo = new AbortController();
    for (const e of ["pointerup", "pointercancel", "blur"]) window.addEventListener(e, () => (letGo.abort(), setHeld(null)), { signal: letGo.signal });
  };
  const off = session == null || busy || loading || !!gone;
  return (
    <div className="efx-stage" onKeyDown={keys}>
      <div className="efx-screen">
        <div className="efx-view" tabIndex={0} aria-label="Effect. Drag to turn, right drag to move, wheel to zoom. Space plays and pauses.">
          <div className="efx-canvas" ref={host} />
          {marks && session != null && (
            <div className="efx-pins">
              {rows.map((r) => (
                <button
                  key={r.point}
                  ref={(el) => void (el ? pins.current.set(r.point, el) : pins.current.delete(r.point))}
                  className={"efx-pin" + (r.byHand ? " hand" : "")}
                  aria-label={`Control point ${r.point}. Drag to move it, or type its place on the right.`}
                  title={`Control point ${r.point}. ${pointSource(r, !!model, info.unstarted)} Drag to move it.`}
                  onPointerDown={(e) => e.currentTarget.setPointerCapture(e.pointerId)}
                  onPointerMove={(e) => drag(e, r.point)}
                >
                  {r.point}
                </button>
              ))}
            </div>
          )}
          {(gone || fault || hud.fault || (none && !hud.drawn)) && (
            <div className="efx-over" role="status">
              <p>{gone ? `With this change the effect cannot be opened, so the picture is the one before it: ${gone}` : (fault ?? hud.fault ?? none)}</p>
              {session === null && !gone && (
                <button className="primary" disabled={busy} onClick={playAnyway}>
                  Play it anyway, with other numbers
                </button>
              )}
            </div>
          )}
          <div className="efx-notes" role="status">
            {again > 0 && !fault && <div className="efx-note">Your change is in. It plays from the start, as going on from here would take too long.</div>}
            {loading && <div className="efx-note">Loading its textures and models…</div>}
            {hud.slow && hud.playing && !hud.fault && <div className="efx-note bad">Slower than real time. No step is skipped.</div>}
            {hud.ended && !none && !gone && !fault && !hud.fault && !loading && (
              <div className="efx-note efx-ended">
                {endedText({ seconds: hud.seconds, byYou: ends != null, unsure })}
                <button className="small-btn" disabled={off} onClick={restart}>
                  <RotateCcw size={12} /> Play it again
                </button>
              </div>
            )}
            {hud.quiet && !hud.ended && !none && !gone && !fault && !hud.fault && !loading && <div className="efx-note">{quietText({ best: info.probe?.most_drawn ? info.probe.best / PROBED : null, playing: hud.playing, lacks, changed: !!without.length || !!Object.keys(hand).length })}</div>}
            {hud.stale && !hud.fault && <div className="efx-note">The view was turned, but this effect is too heavy to play again up to this moment. Its particles still go by the earlier view: play it from the start to see it from here.</div>}
            {unseen && <div className="efx-note">The effect plays on the hero, but the hero cannot be shown: {unseen}.</div>}
            {stuck && (
              <div className="efx-note">
                Paused: it still runs {PATIENCE} s after its end. {stuck}
              </div>
            )}
            {hud.broken && !none && <div className="efx-note">{brokenText(info.points.length > 0)}</div>}
            {!Object.keys(hand).length && !none && tinyText(info) && <div className="efx-note">{tinyText(info)}</div>}
            {!Object.keys(hand).length && !none && farText(info) && <div className="efx-note">{farText(info)}</div>}
            {backdrop === "dark" && !none && needsBackdrop(info) && <div className="efx-note">This effect darkens or brightens what is behind it. Pick the grey background to see it.</div>}
          </div>
        </div>
        <div className="mv-tools">
          <button className="icon-btn" aria-pressed={grid} aria-label="Floor grid" title="Floor grid" onClick={() => setGrid(!grid)}>
            <Grid3x3 size={16} />
          </button>
          {rows.length > 0 && (
            <button className="icon-btn" aria-pressed={marks} aria-label="Control points" title="Show the control points" onClick={() => setMarks(!marks)}>
              <MapPin size={16} />
            </button>
          )}
          {model && (
            <button className="icon-btn" aria-pressed={person} aria-label="The hero" title="Show the hero it plays on" onClick={() => setPerson(!person)}>
              <User size={16} />
            </button>
          )}
          {info.probe?.lit && (
            <button className="icon-btn" aria-pressed={light === "map"} aria-label="Light of the map" title={light === "map" ? "Lit dimly, as on a map at night. Click for white light" : "Lit white. Click for the light of a map at night"} onClick={() => setLight(light === "map" ? "white" : "map")}>
              <Moon size={16} />
            </button>
          )}
          <Popover bare className="icon-btn" panel="efx-picture" title="Background and brightness" label={<Sun size={16} aria-label="Background and brightness" />}>
            <h4 className="pop-h">Background</h4>
            <span className="seg" role="group" aria-label="Background">
              <button className={chosen ? "" : "on"} aria-pressed={!chosen} title={`Grey for effects that get lost before the dark, dark for all others. Now: ${best}`} onClick={() => setChosen(null)}>
                Auto
              </button>
              {(Object.keys(BACKDROPS) as Backdrop[]).map((b) => (
                <button key={b} className={chosen === b ? "on" : ""} aria-pressed={chosen === b} onClick={() => setChosen(b)}>
                  {b[0].toUpperCase() + b.slice(1)}
                </button>
              ))}
            </span>
            <h4 className="pop-h">Brightness of this picture</h4>
            <input type="range" aria-label="Brightness of this picture" title="The file stays as it is. Double-click puts it back." min={-3} max={3} step={0.25} value={Math.log2(exposure)} onChange={(e) => setExposure(2 ** Number(e.target.value))} onDoubleClick={() => setExposure(1)} />
          </Popover>
          <button className="icon-btn" aria-label="Reset the view" title="Reset the view" onClick={() => scene.current?.aim(info.probe)}>
            <Crosshair size={16} />
          </button>
        </div>
      </div>
      <div className="efx-bar">
        <button className="icon-btn" disabled={off} aria-label="Start over" title="Start over (R)" onClick={restart}>
          <SkipBack size={16} />
        </button>
        <button className="icon-btn efx-step" disabled={off} aria-label="One frame back" title="One frame back (,)" onClick={() => step(-1)}>
          <StepBack size={16} />
        </button>
        <button className="icon-btn go" disabled={off} aria-label={hud.playing ? "Pause" : "Play"} title={hud.playing ? "Pause (Space)" : "Play (Space)"} onClick={toggle}>
          {hud.playing ? <Pause size={17} /> : <Play size={17} />}
        </button>
        <button className="icon-btn efx-step" disabled={off} aria-label="One frame on" title="One frame on (.)" onClick={() => step(1)}>
          <StepForward size={16} />
        </button>
        <button className="icon-btn" disabled={off} aria-pressed={loop} aria-label="Repeat" title="Repeat: an effect that has ended starts over by itself. In the game it plays once" onClick={repeat}>
          <Repeat size={16} />
        </button>
        <input
          className="efx-time"
          type="range"
          aria-label="Time"
          title={runsOn ? "Its end is not known, so the slider grows as it plays." : undefined}
          disabled={off}
          min={0}
          max={end}
          value={Math.min(end, hud.tick)}
          onPointerDown={hold}
          onChange={(e) => {
            const p = player.current;
            if (!p) return;
            p.playing = false;
            wish.current = Number(e.target.value);
            setHud((h) => ({ ...h, tick: Number(e.target.value), playing: false }));
          }}
        />
        <span className="efx-num" title={`Frame ${hud.tick}. ${grouped(hud.alive)} ${hud.alive === 1 ? "particle" : "particles"} alive; ${hud.drawn} sprites, strips and models drawn`}>
          {hud.seconds.toFixed(2)} s
        </span>
        <Popover bare className={"efx-end" + (ends != null ? " some" : "")} panel="efx-ends" disabled={off} title="End the effect, as an ability does in the game" label={<><Square size={14} /> <span>{ends == null ? "End it" : `${how === "full" ? "Ends" : "Gone"} at ${(ends / rate).toFixed(2)} s`}</span></>}>
          {(close) => (
            <>
              <button className="pick-row two" onClick={() => (close(), void stop(player.current?.tick ?? 0))}>
                <span>
                  End it now<small>With its ending, if it has one. Abilities end what lasts this way.</small>
                </span>
              </button>
              <button className="pick-row two" onClick={() => (close(), void stop(player.current?.tick ?? 0, "gone"))}>
                <span>
                  Take it away at once<small>Without an ending, as beams and previews of targets end.</small>
                </span>
              </button>
              {ends != null && (
                <button className="pick-row two" onClick={() => (close(), void stop(null))}>
                  <span>
                    Let it play on<small>Nothing tells it to end any more.</small>
                  </span>
                </button>
              )}
            </>
          )}
        </Popover>
        <Popover bare className="efx-speed" panel="efx-how" title="Speed, frame rate and random values" label={<><SlidersHorizontal size={15} /> <span>{speed}×</span></>}>
          <h4 className="pop-h">Speed</h4>
          <span className="seg" role="group" aria-label="Playback speed">
            {SPEEDS.map((v) => (
              <button key={v} disabled={off} className={speed === v ? "on" : ""} aria-pressed={speed === v} onClick={() => setSpeed(v)}>
                {v}×
              </button>
            ))}
          </span>
          <h4 className="pop-h">As the game plays it</h4>
          <label className="efx-field" title="The game simulates one step for every frame it shows, so an effect differs a little between frame rates.">
            Frame rate
            <select disabled={off} value={rate} onChange={(e) => change({ rate: Number(e.target.value) })}>
              {RATES.map((r) => (
                <option key={r} value={r}>
                  {r} fps
                </option>
              ))}
            </select>
          </label>
          <label className="efx-field" title="How the random values are dealt. The game plays its effects without a seed; an effect created with a seed gets its values one particle at a time.">
            Random values
            <select disabled={off} value={seeded ? "seeded" : "game"} onChange={(e) => change({ seeded: e.target.value === "seeded" })}>
              <option value="game">as in the game</option>
              <option value="seeded">fixed seed</option>
            </select>
          </label>
          <div className="efx-field" title="The game picks other random values for every cast. The same number, from 1 to 4,294,967,295, always gives the same one here.">
            {seeded ? "Seed" : "Cast"}
            <span>
              <CastField disabled={off} value={cast} set={(cast) => change({ cast })} />
              <button className="icon-btn" disabled={off} title={seeded ? "Next seed" : "Another cast"} aria-label={seeded ? "Next seed" : "Another cast"} onClick={() => change({ cast: (cast % LAST_CAST) + 1 })}>
                <Dices size={16} />
              </button>
            </span>
          </div>
        </Popover>
      </div>
    </div>
  );
}
