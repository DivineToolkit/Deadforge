// The viewport of the Effects page with the controls below it.
import { useEffect, useRef, useState } from "react";
import { Crosshair, Dices, Grid3x3, Pause, Play, RotateCcw, StepBack, StepForward } from "lucide-react";
import { changeEffect, fetchFrames, fetchTexture } from "./api";
import { nothingSeen, type EffectInfo } from "./info";
import { Player } from "./player";
import { BACKDROPS, EffectScene, type Backdrop } from "./scene";

const RATES = [30, 60, 144, 240];
const SPEEDS = [0.1, 0.25, 0.5, 1, 2];
/** Seconds between two updates of the numbers below the picture. */
const HUD = 0.1;

type Hud = { tick: number; seconds: number; alive: number; drawn: number; slow: boolean; fault: string | null; playing: boolean };
const EMPTY: Hud = { tick: 0, seconds: 0, alive: 0, drawn: 0, slow: false, fault: null, playing: true };

const text = (e: unknown) => String(e instanceof Error ? e.message : e);

export default function EffectStage({ info, active, busy }: { info: EffectInfo; active: boolean; busy: boolean }) {
  const host = useRef<HTMLDivElement>(null);
  const scene = useRef<EffectScene | null>(null);
  const player = useRef<Player | null>(null);
  const [hud, setHud] = useState<Hud>(EMPTY);
  const [fault, setFault] = useState<string | null>(null);
  const [rate, setRate] = useState(60);
  const [speed, setSpeed] = useState(1);
  const [seed, setSeed] = useState(1);
  const [backdrop, setBackdrop] = useState<Backdrop>("dark");
  const [grid, setGrid] = useState(true);
  const [exposure, setExposure] = useState(1);
  const session = info.session;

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
  useEffect(() => scene.current?.backdrop(backdrop), [backdrop]);
  useEffect(() => scene.current?.floor(grid), [grid]);
  useEffect(() => scene.current?.exposure(exposure), [exposure]);
  useEffect(() => {
    if (player.current) player.current.speed = speed;
  }, [speed, info]);

  // Another effect: its pictures first, then it plays from the start.
  useEffect(() => {
    let live = true;
    setHud(EMPTY);
    setFault(null);
    setRate(60);
    setSeed(1);
    scene.current?.clear();
    if (session == null) return;
    const gone: string[] = [];
    const load = info.textures.map((t, i) => (t.error ? null : fetchTexture(session, i).catch((e) => (gone.push(text(e)), null))));
    void Promise.all(load).then((textures) => {
      const s = scene.current;
      if (!live || !s) return;
      try {
        s.load(info, textures);
      } catch (e) {
        setFault(`The effect cannot be drawn: ${text(e)}`);
        return;
      }
      if (gone.length) setFault(gone[0]);
      s.aim(info.probe);
      const p = new Player((from, count) => fetchFrames(session, from, count));
      p.speed = speed;
      player.current = p;
    });
    return () => {
      live = false;
      player.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [info]);

  // The clock runs only while the page is seen.
  useEffect(() => {
    if (!active) return;
    let [frame, last, since] = [0, performance.now(), HUD];
    const run = (now: number) => {
      frame = requestAnimationFrame(run);
      // After a pause of the window the effect goes on where it was.
      const passed = Math.min(0.1, (now - last) / 1000);
      last = now;
      since += passed;
      const [p, s] = [player.current, scene.current];
      if (!s) return;
      if (p?.advance(passed)) s.show(p.frame);
      s.draw();
      if (!p || since < HUD) return;
      since = 0;
      const f = p.frame;
      const next: Hud = {
        tick: f?.tick ?? 0,
        seconds: f?.time ?? 0,
        alive: f?.alive ?? 0,
        drawn: f?.batches.reduce((n, b) => n + b.count, 0) ?? 0,
        slow: p.slow,
        fault: p.fault,
        playing: p.playing,
      };
      setHud((old) => ((Object.keys(next) as (keyof Hud)[]).every((k) => old[k] === next[k]) ? old : next));
    };
    frame = requestAnimationFrame(run);
    return () => cancelAnimationFrame(frame);
  }, [active]);

  const toggle = () => {
    const p = player.current;
    if (!p) return;
    p.playing = !p.playing;
    setHud((h) => ({ ...h, playing: p.playing }));
  };
  const step = (by: number) => player.current?.step(by);
  const restart = () => player.current?.seek(0);
  const change = async (to: { rate?: number; seed?: number }) => {
    const p = player.current;
    if (!p || session == null) return;
    if (to.rate) setRate(to.rate);
    if (to.seed != null) setSeed(to.seed);
    try {
      const generation = await changeEffect(session, to);
      if (player.current !== p) return;
      if (to.rate) p.rate = to.rate;
      // Of two quick changes the later one counts.
      if (generation > p.generation) p.changed(generation, 0);
    } catch (e) {
      setFault(text(e));
    }
  };
  const keys = (e: React.KeyboardEvent) => {
    if ((e.target as HTMLElement).closest("button, input, select")) return;
    const act = ({ " ": toggle, ",": () => step(-1), ".": () => step(1), r: restart } as Record<string, () => void>)[e.key];
    if (!act || e.ctrlKey || e.metaKey || e.altKey) return;
    e.preventDefault();
    act();
  };

  const none = session != null ? nothingSeen(info) : null;
  const end = info.probe?.ends != null ? Math.max(1, Math.round(info.probe.ends * rate)) : null;
  const off = session == null || busy;
  return (
    <div className="efx-stage" onKeyDown={keys}>
      <div className="efx-view" tabIndex={0} aria-label="Effect. Drag to turn, right drag to move, wheel to zoom. Space plays and pauses.">
        <div className="efx-canvas" ref={host} />
        {(fault || hud.fault || none) && (
          <div className="efx-over" role="status">
            <p>{fault ?? hud.fault ?? none}</p>
          </div>
        )}
        {hud.slow && hud.playing && !hud.fault && <div className="efx-slow">Slower than real time. No step is skipped.</div>}
        <div className="efx-tools">
          <span className="seg" role="group" aria-label="Background">
            {(Object.keys(BACKDROPS) as Backdrop[]).map((b) => (
              <button key={b} className={backdrop === b ? "on" : ""} aria-pressed={backdrop === b} onClick={() => setBackdrop(b)}>
                {b[0].toUpperCase() + b.slice(1)}
              </button>
            ))}
          </span>
          <button className={"efx-icon" + (grid ? " on" : "")} aria-pressed={grid} aria-label="Floor grid" title="Floor grid" onClick={() => setGrid(!grid)}>
            <Grid3x3 size={15} />
          </button>
          <button className="efx-icon" aria-label="Reset the view" title="Reset the view" onClick={() => scene.current?.aim(info.probe)}>
            <Crosshair size={15} />
          </button>
          <label className="efx-field" title="Only how bright this picture is. The file stays as it is.">
            Brightness
            <input type="range" min={-3} max={3} step={0.25} value={Math.log2(exposure)} onChange={(e) => setExposure(2 ** Number(e.target.value))} />
          </label>
        </div>
      </div>
      <div className="efx-bar">
        <div className="efx-play">
          <button className="efx-icon" disabled={off} aria-label="Start over" title="Start over (R)" onClick={restart}>
            <RotateCcw size={15} />
          </button>
          <button className="efx-icon" disabled={off} aria-label="One frame back" title="One frame back (,)" onClick={() => step(-1)}>
            <StepBack size={15} />
          </button>
          <button className="efx-icon main" disabled={off} aria-label={hud.playing ? "Pause" : "Play"} title={hud.playing ? "Pause (Space)" : "Play (Space)"} onClick={toggle}>
            {hud.playing ? <Pause size={17} /> : <Play size={17} />}
          </button>
          <button className="efx-icon" disabled={off} aria-label="One frame on" title="One frame on (.)" onClick={() => step(1)}>
            <StepForward size={15} />
          </button>
        </div>
        {end != null ? (
          <input
            className="efx-time"
            type="range"
            aria-label="Time"
            disabled={off}
            min={0}
            max={end}
            value={Math.min(end, hud.tick)}
            onChange={(e) => {
              const p = player.current;
              if (!p) return;
              p.playing = false;
              p.seek(Number(e.target.value));
              setHud((h) => ({ ...h, tick: Number(e.target.value), playing: false }));
            }}
          />
        ) : (
          <span className="efx-time muted small">{session != null && "Has not ended after five seconds"}</span>
        )}
        <span className="efx-num" title={`Frame ${hud.tick}`}>
          {hud.seconds.toFixed(2)} s
        </span>
        <span className="efx-num muted" title={`${hud.drawn} sprites drawn`}>
          {hud.alive.toLocaleString()} {hud.alive === 1 ? "particle" : "particles"}
        </span>
      </div>
      <div className="efx-bar efx-more">
        <span className="efx-field">
          Speed
          <span className="seg" role="group" aria-label="Playback speed">
            {SPEEDS.map((v) => (
              <button key={v} disabled={off} className={speed === v ? "on" : ""} aria-pressed={speed === v} onClick={() => setSpeed(v)}>
                {v}×
              </button>
            ))}
          </span>
        </span>
        <label className="efx-field" title="The game simulates one step for every frame it shows, so an effect differs a little between frame rates.">
          Game frame rate
          <select disabled={off} value={rate} onChange={(e) => void change({ rate: Number(e.target.value) })}>
            {RATES.map((r) => (
              <option key={r} value={r}>
                {r} fps
              </option>
            ))}
          </select>
        </label>
        <label className="efx-field" title="The game picks other random values for every cast. The same number always gives the same cast here.">
          Cast
          <input
            type="number"
            min={0}
            max={9999}
            disabled={off}
            value={seed}
            onChange={(e) => {
              const n = Math.round(Number(e.target.value));
              if (n >= 0 && n <= 9999) void change({ seed: n });
            }}
          />
        </label>
        <button className="small-btn efx-dice" disabled={off} onClick={() => void change({ seed: (seed + 1) % 10000 })}>
          <Dices size={14} /> New cast
        </button>
      </div>
    </div>
  );
}
